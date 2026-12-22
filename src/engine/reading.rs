//! What readers ask of the window: a page, a stream's events and the sums by session.

use super::{Engine, Refusal, State};
use crate::attribution::Kind;
use crate::clock::now_millis;
use crate::wire::{Event, EventPage, EventQuery, Happening, SessionStats, Stats, StatsQuery, Usage};

/// The page's size where `limit` is absent, and the most it may ask.
const DEFAULT_LIMIT: u32 = 100;
const MOST_LIMIT: u32 = 1000;

impl Engine {
  /// The events a page answers (docs/api.md, `GET /events`).
  pub fn page(&self, query: &EventQuery) -> Result<EventPage, Refusal> {
    let limit = limit_of(query.limit)?;
    let filter = Filter::of(query)?;
    let state = self.state();
    if let Some(after) = query.after {
      gone_check(&state, after)?;
      let mut matching = state.window.iter().filter(|event| event.id > after && filter.passes(event));
      let items: Vec<Event> = matching.by_ref().take(limit).cloned().collect();
      let more = matching.next().is_some();
      return Ok(EventPage { items, more });
    }
    let matching: Vec<&Event> = state.window.iter().filter(|event| filter.passes(event)).collect();
    let skip = matching.len().saturating_sub(limit);
    let items = matching.into_iter().skip(skip).cloned().collect();
    Ok(EventPage { items, more: false })
  }

  /// Where a stream starts: after `after`, or after the newest event where none is given.
  pub fn stream_start(&self, after: Option<i64>) -> Result<i64, Refusal> {
    let state = self.state();
    match after {
      Some(after) => {
        gone_check(&state, after)?;
        Ok(after)
      }
      None => Ok(state.next_id - 1),
    }
  }

  /// The events past `after` that `query` lets through, oldest first.
  pub fn events_after(&self, after: i64, filter: &Filter) -> Vec<Event> {
    let state = self.state();
    state
      .window
      .iter()
      .filter(|event| event.id > after && filter.passes(event))
      .cloned()
      .collect()
  }

  /// The window's Usages summed by session (docs/api.md, Stats).
  pub fn stats(&self, query: &StatsQuery) -> Result<Stats, Refusal> {
    if query.since.is_some_and(|since| since < 0) {
      return Err(Refusal::BadRequest("since must be epoch milliseconds, at least 0".into()));
    }
    let state = self.state();
    let since = query
      .since
      .unwrap_or_else(|| state.window.iter().map(|event| event.at).min().unwrap_or_else(now_millis));
    let wanted =
      |session: Option<&str>| query.session_id.as_deref().is_none_or(|want| session == Some(want));
    let mut sessions: Vec<SessionStats> = Vec::new();
    let mut siren_count = 0;
    for event in state.window.iter().filter(|event| event.at >= since) {
      match &event.happening {
        Happening::Siren(siren) if wanted(siren.session_id.as_deref()) => siren_count += 1,
        Happening::Usage(usage) if !usage.session_id.is_empty() && wanted(Some(&usage.session_id)) => {
          let index = match sessions.iter().position(|sums| sums.session_id == usage.session_id) {
            Some(index) => index,
            None => {
              sessions.push(SessionStats {
                session_id: usage.session_id.clone(),
                project_name: String::new(),
                harness_name: String::new(),
                model_name: None,
                request_count: 0,
                new_token_count: 0,
                cached_token_count: 0,
                output_token_count: 0,
                cached_share: None,
                cold_count: 0,
                first_at: usage.at,
                last_at: usage.at,
              });
              sessions.len() - 1
            }
          };
          add_usage(&mut sessions[index], usage);
        }
        _ => {}
      }
    }
    for sums in &mut sessions {
      let total = sums.cached_token_count + sums.new_token_count;
      sums.cached_share = (total > 0).then(|| sums.cached_token_count as f64 / total as f64);
    }
    sessions.sort_by_key(|sums| std::cmp::Reverse(sums.last_at));
    Ok(Stats {
      sessions,
      siren_count,
      since,
    })
  }
}

/// Which events a reader asked for: by kind and by session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
  kinds: Option<Vec<String>>,
  session_id: Option<String>,
}

impl Filter {
  /// The filter a query names; an unknown kind is refused.
  pub fn of(query: &EventQuery) -> Result<Filter, Refusal> {
    let kinds = match query.kinds.as_deref() {
      None => None,
      Some(kinds) => {
        let kinds: Vec<String> = kinds
          .split(',')
          .map(str::trim)
          .filter(|kind| !kind.is_empty())
          .map(Into::into)
          .collect();
        if let Some(unknown) = kinds.iter().find(|kind| !crate::wire::EVENT_KINDS.contains(&kind.as_str()))
        {
          return Err(Refusal::BadRequest(format!(
            "kinds names {unknown}, which is none of {}",
            crate::wire::EVENT_KINDS.join(", ")
          )));
        }
        Some(kinds)
      }
    };
    Ok(Filter {
      kinds,
      session_id: query.session_id.clone(),
    })
  }

  pub fn passes(&self, event: &Event) -> bool {
    let kind = event.happening.kind();
    self.kinds.as_ref().is_none_or(|kinds| kinds.iter().any(|want| want == kind))
      && self.session_id.as_deref().is_none_or(|want| event.happening.session_id() == Some(want))
  }
}

fn limit_of(limit: Option<u32>) -> Result<usize, Refusal> {
  match limit.unwrap_or(DEFAULT_LIMIT) {
    limit @ 1..=MOST_LIMIT => Ok(limit as usize),
    _ => Err(Refusal::BadRequest(format!("limit must be 1 to {MOST_LIMIT}"))),
  }
}

/// A cursor from before the window cannot be resumed from.
fn gone_check(state: &State, after: i64) -> Result<(), Refusal> {
  let start = state.window_start();
  if after < start - 1 {
    return Err(Refusal::Gone(format!(
      "the window starts at event {start}; read the page again without a cursor"
    )));
  }
  Ok(())
}

fn add_usage(sums: &mut SessionStats, usage: &Usage) {
  sums.project_name = usage.project_name.clone();
  sums.harness_name = usage.harness_name.clone();
  sums.model_name = usage.model_name.clone();
  if usage.new_token_count + usage.cached_token_count + usage.output_token_count > 0 {
    sums.request_count += 1;
  }
  sums.new_token_count += usage.new_token_count;
  sums.cached_token_count += usage.cached_token_count;
  sums.output_token_count += usage.output_token_count;
  if usage.kind == Kind::Cold {
    sums.cold_count += 1;
  }
  sums.first_at = sums.first_at.min(usage.at);
  sums.last_at = sums.last_at.max(usage.at);
}
