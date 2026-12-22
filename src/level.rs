//! The alert level a Usage carries (docs/api.md, Usage).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::attribution::Kind;
use crate::config::Config;
use crate::models::Backend;

/// A Usage's `level`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Level {
  Info,
  Yellow,
  /// Sounds the siren.
  Red,
}

/// A transcript Usage's level: red for a cold or growth request at or past the red line and for a
/// refusal; yellow for a cold, growth or start request at or past the yellow line and for a limit, an
/// error or a compact; info otherwise. A local backend bills nothing, so it never sounds: its red is
/// yellow.
pub fn level_for(kind: Kind, new: u64, backend: Backend, config: &Config) -> Level {
  let level = match kind {
    Kind::Cold | Kind::Growth if new >= config.red_new_tokens => Level::Red,
    Kind::Refusal => Level::Red,
    Kind::Cold | Kind::Growth | Kind::Start if new >= config.yellow_new_tokens => Level::Yellow,
    Kind::Quota | Kind::Error | Kind::Compact => Level::Yellow,
    _ => Level::Info,
  };
  if backend == Backend::Local && level == Level::Red { Level::Yellow } else { level }
}
