//! The engine: the transcripts it tails and their offsets, the sessions, the event window and its durable
//! log, the burst window and the settings (docs/api.md, Events).
//!
//! All of that mutable state sits behind one lock, so the scan, the posting callers and the readers never
//! see it half-changed. Files are read and written outside it; the event log has a lock of its own,
//! shared by the append and the prune rewrite.

mod event_log;
mod reading;
mod scan;

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs;
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{Map, Value, json};
use tokio::sync::watch;

pub use self::event_log::load_window;
pub use self::reading::Filter;
use self::scan::read_offsets;
use crate::attribution::Kind;
use crate::burst::{Recent, burst_summary};
use crate::clock::now_millis;
use crate::config::Config;
use crate::data_dir::DataDir;
use crate::level::Level;
use crate::log::{Log, LogLevel};
use crate::models::Backend;
use crate::posted::{Previous, posted_usage};
use crate::session::Session;
use crate::text::{first_chars, thousands};
use crate::wire::{Event, Happening, NewUsage, Settings, SettingsPatch, Siren, SirenPart, Usage};

/// A red request or a burst handed to whatever sounds the siren.
#[derive(Clone, Debug, PartialEq)]
pub struct Alert {
  pub kind: Kind,
  pub project: String,
  /// The session it belongs to; empty for a burst.
  pub sid: String,
  pub new: u64,
  pub read: u64,
  pub requests: u64,
  pub note: String,
  /// A burst's projects, largest first.
  pub parts: Vec<SirenPart>,
  /// Sound it whatever the cooldown.
  pub force: bool,
  /// The readable name of the model of a request that has no rate; none for a priced request and for
  /// a burst.
  pub unpriced_model: Option<String>,
}

/// What sounds an alert. None where its cooldown keeps it quiet; else whether sound or voice went out,
/// which only an `armed` siren lets them.
pub trait AlertHook: Send + Sync {
  fn alert(&self, alert: &Alert, armed: bool) -> Option<bool>;
}

/// The hook of an engine that raises every alert and sounds none.
pub struct Silent;

impl AlertHook for Silent {
  fn alert(&self, _alert: &Alert, _armed: bool) -> Option<bool> {
    Some(false)
  }
}

/// Why a request was refused, with the code the route answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
  BadRequest(String),
  Conflict(String),
  Gone(String),
}

struct State {
  config: Config,
  sessions: HashMap<String, Session>,
  offsets: BTreeMap<String, u64>,
  /// The newest `ring` events, oldest first.
  window: VecDeque<Event>,
  /// The number the next event takes.
  next_id: i64,
  /// The requests of the burst window, by when they went out.
  recent: VecDeque<Recent>,
  last_burst_ms: i64,
  files_watched: usize,
  /// The models an unpriced Usage has been logged for.
  unpriced_logged: HashSet<Option<String>>,
}

impl State {
  /// Number an event and keep it in the window.
  fn record(&mut self, at: i64, happening: Happening) -> Event {
    let event = Event {
      id: self.next_id,
      at,
      happening,
    };
    self.next_id += 1;
    self.window.push_back(event.clone());
    while self.window.len() > self.config.ring.max(1) {
      self.window.pop_front();
    }
    event
  }

  /// The number of the first event the window holds, or of the next one where it holds none.
  fn window_start(&self) -> i64 {
    self.window.front().map_or(self.next_id, |event| event.id)
  }

  fn usages(&self) -> impl Iterator<Item = &Usage> {
    self.window.iter().filter_map(|event| match &event.happening {
      Happening::Usage(usage) => Some(usage.as_ref()),
      _ => None,
    })
  }
}

pub struct Engine {
  state: Mutex<State>,
  events_file: Mutex<()>,
  data: DataDir,
  log: Arc<Log>,
  hook: Arc<dyn AlertHook>,
  newest: watch::Sender<i64>,
}

impl Engine {
  /// An engine over `data`, restoring the offsets and the newest `ring` events of the event log; the
  /// numbering carries on past the highest number in the log. A `state.json` that stands but cannot be
  /// read is an error naming the file.
  pub fn new(
    config: Config,
    data: DataDir,
    log: Arc<Log>,
    hook: Arc<dyn AlertHook>,
  ) -> Result<Engine, String> {
    if let Err(why) = fs::create_dir_all(data.root()) {
      log.error("data directory not made", json!({"dir": data.root(), "err": why.to_string()}));
    }
    let offsets = read_offsets(&data.state())?;
    let (window, highest) = load_window(&data.events(), config.ring);
    let state = State {
      sessions: HashMap::new(),
      offsets,
      window,
      next_id: highest + 1,
      recent: VecDeque::new(),
      last_burst_ms: 0,
      files_watched: 0,
      unpriced_logged: HashSet::new(),
      config,
    };
    let (newest, _) = watch::channel(highest);
    Ok(Engine {
      state: Mutex::new(state),
      events_file: Mutex::new(()),
      data,
      log,
      hook,
      newest,
    })
  }

  fn state(&self) -> MutexGuard<'_, State> {
    self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
  }

  pub fn log(&self) -> &Log {
    &self.log
  }

  pub fn data_dir(&self) -> &DataDir {
    &self.data
  }

  /// A copy of the configuration as now held.
  pub fn config(&self) -> Config {
    self.state().config.clone()
  }

  /// The number of the newest event, which moves whenever one is recorded.
  pub fn subscribe(&self) -> watch::Receiver<i64> {
    self.newest.subscribe()
  }

  /// A copy of the window, oldest first.
  pub fn window(&self) -> Vec<Event> {
    self.state().window.iter().cloned().collect()
  }

  /// How many transcripts the last scan watched.
  pub fn files_watched(&self) -> usize {
    self.state().files_watched
  }

  /// Check one posted request (docs/api.md, `POST /events`) and make its Usage, read against what the
  /// window holds of its session.
  pub fn posted(&self, body: NewUsage) -> Result<Usage, String> {
    let state = self.state();
    let harness = body.harness_name.as_deref().unwrap_or("").trim();
    let session = body.session_id.trim();
    let model = body.model_name.trim();
    let mut previous = Previous::default();
    for usage in state.usages().filter(|usage| usage.session_id == session) {
      previous.seen |= usage.harness_name == harness && usage.model_name.as_deref() == Some(model);
      previous.at = Some(usage.at);
      previous.context_token_count = usage.context_token_count;
    }
    posted_usage(body, previous, &state.config)
  }

  // ---- recording

  /// Record a Usage: number it into the window, append it to the event log and log a notable one. Unless
  /// `quiet`, it also enters the burst window, a red Usage is handed to the alert hook, and a burst past
  /// `burst_red_tokens` raises a burst alert; each alert raised is recorded as a Siren. The Usage's
  /// event.
  pub fn record_usage(&self, usage: Usage, quiet: bool) -> Event {
    let now = now_millis();
    let notable = matches!(usage.level, Level::Yellow | Level::Red)
      || matches!(usage.kind, Kind::Refusal | Kind::Quota | Kind::Cmd | Kind::Compact);
    let summary = notable.then(|| summary_line(&usage));
    let red = red_alert(&usage);
    let unpriced = usage.unpriced.then(|| (usage.model_name.clone(), usage.model_label.clone()));
    let (backend, new, at, project, read) = (
      usage.backend,
      usage.new_token_count,
      usage.at,
      usage.project_name.clone(),
      usage.cached_token_count,
    );

    let mut alerts = Vec::new();
    let (event, armed) = {
      let mut state = self.state();
      let event = state.record(at, Happening::Usage(Box::new(usage)));
      let first_unpriced = unpriced.filter(|(model, _)| state.unpriced_logged.insert(model.clone()));
      if let Some((model, label)) = first_unpriced {
        self
          .log
          .warn(&format!("unpriced model {label}: no rate, no cost"), json!({"model": model}));
      }
      if !quiet {
        if backend != Backend::Local && new > 0 {
          // The window is measured by when the request went out: by when the line was read, a
          // transcript written late, a finished subagent flushing at once, would pack requests from
          // different minutes into one window.
          state.recent.push_back(Recent {
            at: at as f64 / 1000.0,
            new,
            project,
            read,
          });
        }
        alerts.extend(red);
        alerts.extend(burst_alert(&mut state, now));
      }
      (event, state.config.armed)
    };
    self.keep(&event);
    if let Some((level, message, fields)) = summary {
      self.log.line(level, &message, fields);
    }
    for alert in &alerts {
      if let Some(audible) = self.hook.alert(alert, armed) {
        self.record(Happening::Siren(siren_of(alert, now, audible)));
      }
    }
    event
  }

  /// Number an event recorded now into the window and keep it in the event log.
  pub fn record(&self, happening: Happening) -> Event {
    let event = self.state().record(now_millis(), happening);
    self.keep(&event);
    event
  }

  /// Append an event to the event log and tell the readers waiting on the stream.
  fn keep(&self, event: &Event) {
    if let Err(why) = self.append(event) {
      self.log.error("events append failed", json!({"err": why.to_string()}));
    }
    self.newest.send_replace(event.id);
  }

  /// Sound the siren once as a red cold alert, whatever the cooldown; whether sound or voice went out.
  pub fn test_siren(&self) -> bool {
    let armed = self.state().config.armed;
    let alert = Alert {
      kind: Kind::Cold,
      project: "test".into(),
      sid: "test".into(),
      new: 123_456,
      read: 0,
      requests: 1,
      note: "manual test".into(),
      parts: Vec::new(),
      force: true,
      unpriced_model: None,
    };
    match self.hook.alert(&alert, armed) {
      Some(sounded) => sounded,
      None => {
        self.log.error("siren test not raised: the alert hook kept it quiet", json!({}));
        false
      }
    }
  }

  // ---- the settings

  pub fn settings(&self) -> Settings {
    self.state().config.settings()
  }

  /// Check and apply a settings patch: the settings after it, and the config keys it changed as they are
  /// merged into the config file. A change records a `settings.changed` event.
  pub fn change_settings(&self, patch: &SettingsPatch) -> Result<(Settings, Map<String, Value>), Refusal> {
    if patch.ttl_ms == Some(0) {
      return Err(Refusal::BadRequest("ttlMs must be above 0".into()));
    }
    if patch.threshold == Some(0) {
      return Err(Refusal::BadRequest("threshold must be above 0".into()));
    }
    let (settings, changed) = {
      let mut state = self.state();
      let yellow = state.config.yellow_new_tokens;
      if let Some(threshold) = patch.threshold
        && threshold <= yellow
      {
        return Err(Refusal::Conflict(format!(
          "threshold must stay above the yellow line, {yellow} new tokens"
        )));
      }
      let changed = state.config.apply(patch);
      (state.config.settings(), changed)
    };
    if !changed.is_empty() {
      self.record(Happening::Settings(settings));
    }
    Ok((settings, changed))
  }
}

/// The alert a red Usage raises.
fn red_alert(usage: &Usage) -> Option<Alert> {
  (usage.level == Level::Red).then(|| Alert {
    kind: usage.kind,
    project: usage.project_name.clone(),
    sid: usage.session_id.clone(),
    new: usage.new_token_count,
    read: usage.cached_token_count,
    requests: 1,
    note: usage.note.clone(),
    parts: Vec::new(),
    force: false,
    unpriced_model: usage.unpriced.then(|| usage.model_label.clone()),
  })
}

/// Drop the requests that left the burst window; the burst alert where what stays reaches the burst line and
/// none was raised within the window.
fn burst_alert(state: &mut State, now: i64) -> Option<Alert> {
  let window_ms = (state.config.burst_window_s * 1000.0) as i64;
  let cutoff = (now - window_ms) as f64 / 1000.0;
  state.recent.retain(|request| request.at >= cutoff);
  let burst = burst_summary(&state.recent);
  if burst.new < state.config.burst_red_tokens || now - state.last_burst_ms <= window_ms {
    return None;
  }
  state.last_burst_ms = now;
  let owners: Vec<&str> = burst.parts.iter().take(4).map(|part| part.project_name.as_str()).collect();
  Some(Alert {
    kind: Kind::Burst,
    project: owners.join(","),
    sid: String::new(),
    new: burst.new,
    read: burst.read,
    requests: burst.req,
    note: format!("{} req in {}s", burst.req, whole_number(state.config.burst_window_s)),
    parts: burst.parts,
    force: true,
    unpriced_model: None,
  })
}

/// The Siren an alert raised at `at`.
fn siren_of(alert: &Alert, at: i64, audible: bool) -> Siren {
  Siren {
    kind: alert.kind,
    at,
    session_id: (!alert.sid.is_empty()).then(|| alert.sid.clone()),
    project_name: alert.project.clone(),
    new_token_count: alert.new,
    cached_token_count: alert.read,
    request_count: alert.requests,
    note: alert.note.clone(),
    parts: alert.parts.clone(),
    audible,
  }
}

/// A notable Usage's log line: its level, its message and its fields.
fn summary_line(usage: &Usage) -> (LogLevel, String, Value) {
  let level = if usage.level == Level::Red { LogLevel::Warn } else { LogLevel::Info };
  let message = format!(
    "{} {}/{} {} +{} read={} {} «{}»",
    usage.kind.as_str().to_uppercase(),
    usage.project_name,
    first_chars(&usage.session_id, 8),
    usage.model_label,
    thousands(usage.new_token_count),
    thousands(usage.cached_token_count),
    usage.note,
    usage.request_label
  );
  (
    level,
    message,
    json!({"lvl": usage.level, "cost": usage.cost_usd, "unpriced": usage.unpriced, "actor": usage.actor_name}),
  )
}

/// Seconds as the burst note writes them: whole seconds without a fraction.
fn whole_number(seconds: f64) -> String {
  if seconds.fract() == 0.0 { format!("{}", seconds as i64) } else { seconds.to_string() }
}
