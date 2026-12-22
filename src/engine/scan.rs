//! Tailing the transcripts: which files are watched, how far each is read and the offsets kept in
//! `state.json`.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::{Value, json};

use super::{Engine, State};
use crate::clock::now_millis;
use crate::files::replace_file;
use crate::projects::{proj_dirs, project_of};
use crate::transcript::{Origin, read_line};
use crate::wire::Usage;

impl Engine {
  /// Keep the transcript offsets, by an atomic replace.
  pub fn save(&self) {
    let offsets = self.state().offsets.clone();
    if let Err(why) =
      replace_file(&self.data.state(), json!({"offsets": offsets}).to_string().as_bytes(), None)
    {
      self.log.error("state save failed", json!({"err": why.to_string()}));
    }
  }

  /// The transcripts modified within `recent_hours`: sessions and their subagents, under every root.
  pub fn files(&self) -> Vec<PathBuf> {
    let config = self.config();
    let horizon = SystemTime::now()
      .checked_sub(std::time::Duration::from_secs_f64(config.recent_hours.max(0.0) * 3600.0))
      .unwrap_or(SystemTime::UNIX_EPOCH);
    let mut found = Vec::new();
    for root in proj_dirs(&config) {
      let root = glob::Pattern::escape(&root.to_string_lossy());
      for pattern in ["*/*.jsonl", "*/*/subagents/*.jsonl"] {
        let Ok(paths) = glob::glob(&format!("{root}/{pattern}")) else { continue };
        for path in paths.filter_map(Result::ok) {
          if fs::metadata(&path).and_then(|meta| meta.modified()).is_ok_and(|at| at >= horizon) {
            found.push(path);
          }
        }
      }
    }
    found
  }

  /// One pass of the scan loop: tail every recent transcript and record what it says; the number of
  /// files watched.
  pub fn scan_all(&self) -> usize {
    let files = self.files();
    self.state().files_watched = files.len();
    for path in &files {
      for usage in self.scan(path, i64::MIN) {
        self.record_usage(usage, false);
      }
    }
    files.len()
  }

  /// At start, read the transcripts modified within `backfill_hours` from their beginning, recording
  /// only the Usages inside that span, silently and in time order, and skip every other unread
  /// transcript to its end.
  pub fn backfill(&self) {
    let horizon = now_millis() - (self.config().backfill_hours * 3_600_000.0) as i64;
    let mut found = Vec::new();
    for path in self.files() {
      let key = path.to_string_lossy().into_owned();
      if self.state().offsets.contains_key(&key) {
        continue;
      }
      let Ok(meta) = fs::metadata(&path) else { continue };
      if modified_millis(&meta) >= horizon {
        self.state().offsets.insert(key, 0);
        found.extend(self.scan(&path, horizon));
      } else {
        self.state().offsets.insert(key, meta.len());
      }
    }
    found.sort_by_key(|usage| usage.at);
    let added = found.len();
    for usage in found {
      self.record_usage(usage, true);
    }
    self.save();
    let files = self.state().offsets.len();
    self.log.info("backfill done", json!({"events": added, "files": files}));
  }

  /// Without a backfill: every recent transcript not read before is taken from its end.
  pub fn skip_unread(&self) {
    let files = self.files();
    let mut state = self.state();
    for path in files {
      if let Ok(meta) = fs::metadata(&path) {
        state.offsets.entry(path.to_string_lossy().into_owned()).or_insert(meta.len());
      }
    }
  }

  /// Read the lines added to one transcript since its offset, up to the last whole line; the Usages they
  /// make at or after `min_at`, in the order of the file.
  pub fn scan(&self, path: &Path, min_at: i64) -> Vec<Usage> {
    let key = path.to_string_lossy().into_owned();
    let Ok(size) = fs::metadata(path).map(|meta| meta.len()) else { return Vec::new() };
    let mut offset = self.state().offsets.get(&key).copied().unwrap_or(0);
    if size < offset {
      offset = 0;
    }
    if size == offset {
      return Vec::new();
    }
    let Ok(data) = read_from(path, offset) else { return Vec::new() };
    let whole = data.iter().rposition(|&byte| byte == b'\n').map_or(0, |at| at + 1);
    let data = &data[..whole];
    self.state().offsets.insert(key, offset + whole as u64);

    let config = self.config();
    let owner = project_of(path, &config);
    let file_name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let origin = Origin {
      sid: file_name.strip_suffix(".jsonl").unwrap_or(&file_name).into(),
      project: owner.project,
      is_agent: owner.is_agent,
      parent: owner.parent,
    };
    let mut found = Vec::new();
    for raw in data.split(|&byte| byte == b'\n').filter(|raw| !raw.is_empty()) {
      let Ok(line) = serde_json::from_slice::<Value>(raw) else { continue };
      if let Some(usage) = self.handle(&line, &origin)
        && usage.at >= min_at
      {
        found.push(usage);
      }
    }
    found
  }

  /// Read one parsed transcript line into its session; the Usage it makes, if any.
  pub fn handle(&self, line: &Value, origin: &Origin) -> Option<Usage> {
    let mut state = self.state();
    let State {
      sessions, config, ..
    } = &mut *state;
    let session = sessions.entry(origin.sid.clone()).or_default();
    read_line(line, origin, session, config)
  }
}

fn modified_millis(meta: &fs::Metadata) -> i64 {
  meta
    .modified()
    .ok()
    .and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok())
    .map_or(0, |since| since.as_millis() as i64)
}

/// The offsets `state.json` holds; none where the file does not stand, an error naming it where it
/// cannot be read or does not hold the offsets.
pub(super) fn read_offsets(path: &Path) -> Result<BTreeMap<String, u64>, String> {
  let bytes = match fs::read(path) {
    Ok(bytes) => bytes,
    Err(why) if why.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
    Err(why) => return Err(format!("{} cannot be read: {why}", path.display())),
  };
  let state: Value = serde_json::from_slice(&bytes)
    .map_err(|why| format!("{} does not read as JSON: {why}", path.display()))?;
  let offsets = state
    .get("offsets")
    .cloned()
    .ok_or_else(|| format!("{} holds no `offsets`", path.display()))?;
  serde_json::from_value(offsets).map_err(|why| {
    format!("{} holds `offsets` that are not file names and byte counts: {why}", path.display())
  })
}

fn read_from(path: &Path, offset: u64) -> io::Result<Vec<u8>> {
  let mut file = fs::File::open(path)?;
  file.seek(SeekFrom::Start(offset))?;
  let mut data = Vec::new();
  file.read_to_end(&mut data)?;
  Ok(data)
}
