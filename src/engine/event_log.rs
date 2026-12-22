//! The durable event log, `events.jsonl`: the append, the window restored from it at start and the prune
//! of old lines; the append and the prune hold the file's lock.

use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

use serde_json::json;

use super::Engine;
use crate::clock::now_millis;
use crate::files::replace_file;
use crate::wire::Event;

impl Engine {
  pub(super) fn append(&self, event: &Event) -> io::Result<()> {
    let line = serde_json::to_string(event).map_err(io::Error::other)?;
    let _held = self.events_file.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut file = OpenOptions::new().create(true).append(true).open(self.data.events())?;
    file.write_all(format!("{line}\n").as_bytes())
  }

  /// Drop the event-log lines older than `retention_days`, by an atomic rewrite; 0 keeps everything. A
  /// line that is no event stops the prune with an error naming the file and the line, and the file stays
  /// as it was.
  pub fn prune_events(&self) -> Result<(), String> {
    let days = self.config().retention_days;
    let path = self.data.events();
    if days <= 0.0 || !path.exists() {
      return Ok(());
    }
    let horizon = now_millis() - (days * 86_400_000.0) as i64;
    let (removed, kept) = {
      let _held = self.events_file.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
      prune_file(&path, horizon)?
    };
    if removed > 0 {
      self
        .log
        .info("events pruned", json!({"removed": removed, "kept": kept, "retention_days": days}));
    }
    Ok(())
  }
}

/// The newest `limit` events of the event log, and the highest number in it; a line of another shape is
/// skipped and does not cost the rest.
pub fn load_window(path: &Path, limit: usize) -> (VecDeque<Event>, i64) {
  let mut window = VecDeque::new();
  let mut highest = 0;
  let Ok(text) = fs::read(path) else { return (window, highest) };
  for raw in text.split(|&byte| byte == b'\n') {
    let Ok(event) = serde_json::from_slice::<Event>(raw) else { continue };
    highest = highest.max(event.id);
    if limit > 0 {
      if window.len() == limit {
        window.pop_front();
      }
      window.push_back(event);
    }
  }
  (window, highest)
}

/// Keep the event-log lines recorded at or after `horizon`. Rewritten only when something goes; the
/// number removed and kept. A line that is no event is an error naming the file and the line, and
/// nothing is rewritten.
fn prune_file(path: &Path, horizon: i64) -> Result<(usize, usize), String> {
  let text = fs::read(path).map_err(|why| format!("{} cannot be read: {why}", path.display()))?;
  let mut kept = Vec::new();
  let mut removed = 0;
  let mut kept_count = 0;
  for (index, raw) in text.split(|&byte| byte == b'\n').enumerate() {
    if raw.iter().all(u8::is_ascii_whitespace) {
      continue;
    }
    let at = serde_json::from_slice::<Event>(raw)
      .map_err(|why| format!("{} line {} is no event: {why}", path.display(), index + 1))?
      .at;
    if at >= horizon {
      kept.extend_from_slice(raw);
      kept.push(b'\n');
      kept_count += 1;
    } else {
      removed += 1;
    }
  }
  if removed > 0 {
    replace_file(path, &kept, None)
      .map_err(|why| format!("{} cannot be rewritten: {why}", path.display()))?;
  }
  Ok((removed, kept_count))
}
