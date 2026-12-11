//! Model identifiers: their estimated rates, the backend that bills them, and the readable name every
//! screen shows.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// USD per million tokens, estimates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rates {
  pub input: f64,
  pub cache_write: f64,
  pub cache_read: f64,
}

const fn rates(input: f64, cache_write: f64, cache_read: f64) -> Rates {
  Rates {
    input,
    cache_write,
    cache_read,
  }
}

/// Per model prefix, the first match wins.
pub const RATES: &[(&str, Rates)] = &[
  ("claude-fable-5-1", rates(10.0, 12.5, 0.25)),
  ("claude-fable-5", rates(10.0, 12.5, 0.25)),
  ("claude-opus-5", rates(5.0, 6.25, 0.5)),
  ("claude-sonnet-5", rates(3.0, 3.75, 0.3)),
  ("claude-haiku-4-5", rates(1.0, 1.25, 0.1)),
  ("claude-opus-4", rates(15.0, 18.75, 1.5)),
  ("claude-sonnet-4", rates(3.0, 3.75, 0.3)),
];

/// A Usage's `backend`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
  Anthropic,
  Local,
  Openai,
  Openrouter,
  /// No line named the backend and the model does not say.
  Unknown,
}

impl Backend {
  pub fn as_str(self) -> &'static str {
    match self {
      Backend::Anthropic => "anthropic",
      Backend::Local => "local",
      Backend::Openai => "openai",
      Backend::Openrouter => "openrouter",
      Backend::Unknown => "unknown",
    }
  }
}

/// How a request is billed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Billing {
  /// A listed Claude model: its rates.
  Priced(Rates),
  /// A backend that is named and has no estimate here: its cost is 0.
  Unbilled,
  /// No rate is known: no cost is given.
  Unpriced,
}

impl Billing {
  /// The estimated USD of one request's counts, rounded to the thousandth; none where unpriced.
  pub fn cost_usd(self, input: u64, cache_write: u64, read: u64) -> Option<f64> {
    let cost = match self {
      Billing::Priced(rates) => {
        (input as f64 * rates.input
          + cache_write as f64 * rates.cache_write
          + read as f64 * rates.cache_read)
          / 1e6
      }
      Billing::Unbilled => 0.0,
      Billing::Unpriced => return None,
    };
    Some((cost * 1000.0).round() / 1000.0)
  }
}

/// A request's billing and backend. A backend the line or the poster `named` is taken as it says and
/// has no estimate here. Otherwise a listed Claude model bills Anthropic at its rates, a Claude model
/// the table does not list bills Anthropic unpriced, and any other model, or none, is unpriced with no
/// backend known.
pub fn billing_for(model: Option<&str>, named: Option<Backend>) -> (Billing, Backend) {
  if let Some(backend) = named {
    return (Billing::Unbilled, backend);
  }
  let Some(model) = model.map(str::to_lowercase).filter(|model| model.starts_with("claude")) else {
    return (Billing::Unpriced, Backend::Unknown);
  };
  match RATES.iter().find(|(prefix, _)| model.starts_with(prefix)) {
    Some(&(_, rates)) => (Billing::Priced(rates), Backend::Anthropic),
    None => (Billing::Unpriced, Backend::Anthropic),
  }
}

/// Model identifier prefix → readable name, the first match wins. The table, the page and the alert
/// text all read this one list, so a model never shows under two names.
pub const MODEL_NAMES: &[(&str, &str)] = &[
  ("claude-fable-5-1", "Fable 5.1"),
  ("claude-fable-5", "Fable 5"),
  ("claude-opus-5", "Opus 5"),
  ("claude-opus-4-8", "Opus 4.8"),
  ("claude-opus-4", "Opus 4"),
  ("claude-sonnet-5", "Sonnet 5"),
  ("claude-sonnet-4", "Sonnet 4"),
  ("claude-haiku-4-5", "Haiku 4.5"),
  ("claude-haiku", "Haiku"),
];

/// The readable name of a model: its listed name, `sys` for the CLI's synthetic lines, else the
/// identifier itself.
pub fn model_name(model: &str) -> &str {
  if let Some((_, name)) = MODEL_NAMES.iter().find(|(prefix, _)| model.starts_with(prefix)) {
    return name;
  }
  match model {
    "<synthetic>" => "sys",
    _ => model,
  }
}

/// What a row with no model shows in place of a name.
pub const NO_MODEL_LABEL: &str = "?";

/// The readable name of a line's model, `?` where it has none.
pub fn model_label(model: Option<&str>) -> &str {
  model.map_or(NO_MODEL_LABEL, model_name)
}
