//! The cause ladder and the TTL choice.

use std::path::Path;

use cache_siren::{Cause, Config, Flags, Kind, Request};
use serde_json::json;

#[test]
fn ttl_is_chosen_by_mode_and_longest_model_prefix() {
  let config = Config {
    ttl_s: 99.into(),
    ttl_by_mode_model_s: serde_json::from_value(json!({
      "claude-code": {"claude-sonnet": 600, "claude-sonnet-5": 300, "*": 3600},
      "codex": {"gpt-5.6": 1800},
      "openrouter": {},
    }))
    .unwrap(),
    ..Config::defaults(Path::new("/nonexistent"))
  };

  assert_eq!(config.ttl_for("claude-code", Some("claude-sonnet-5-20260901")), Some(300.0));
  assert_eq!(config.ttl_for("claude-code", Some("claude-opus-5")), Some(3600.0));
  assert_eq!(config.ttl_for("codex", Some("gpt-5.6-sol")), Some(1800.0));
  assert_eq!(config.ttl_for("openrouter", Some("anthropic/claude-sonnet-5")), None);
  assert_eq!(config.ttl_for("unlisted", Some("some-model")), Some(99.0));
  assert_eq!(config.ttl_for("claude-code", None), Some(3600.0), "no model reads the harness's `*`");
}

/// The ladder under the default configuration, one row a rung or a boundary; the lifetime is an hour and the
/// session's previous model is `claude-opus-5` unless the row is its first request.
#[test]
fn each_request_is_named_by_the_first_cause_that_holds() {
  let opus = "claude-opus-5";
  let sonnet = "claude-sonnet-5";
  let flag = |set: fn(&mut Flags)| {
    let mut flags = Flags::default();
    set(&mut flags);
    flags
  };
  let none = Flags::default();
  let refusal = flag(|flags| flags.refusal = true);
  let effort = flag(|flags| flags.effort_model = true);
  let compact = flag(|flags| flags.compact = true);
  let tool_search = flag(|flags| flags.tool_search = true);
  let image = flag(|flags| flags.image = true);

  use Cause::*;
  use Kind::{Cold, Growth, Start, Warm};
  for (kind, flags, model, last, gap, read, prev, cause) in [
    (Start, none, opus, None, None, 0, 0, Some(SessionStart)),
    (Cold, none, sonnet, Some(opus), Some(120.0), 0, 34177, Some(ModelSwitch)),
    (Growth, refusal, opus, Some(opus), Some(120.0), 2315, 34177, Some(ModelSwitch)),
    (Cold, compact, opus, Some(opus), Some(120.0), 0, 34177, Some(Compact)),
    (Cold, effort, opus, Some(opus), Some(120.0), 0, 34177, Some(EffortModel)),
    (Cold, none, sonnet, Some(sonnet), Some(301.0), 0, 0, Some(Unknown)),
    (Cold, none, sonnet, Some(sonnet), Some(3601.0), 0, 0, Some(TtlExpired)),
    (Cold, none, opus, Some(opus), Some(3601.0), 0, 40410, Some(TtlExpired)),
    (Cold, none, opus, Some(opus), Some(3600.0), 0, 40410, Some(PrefixChanged)),
    (Cold, none, opus, Some(opus), Some(300.0), 0, 693617, Some(PrefixChanged)),
    (Growth, none, opus, Some(opus), Some(3382.0), 2315, 34177, Some(PrefixChanged)),
    (Growth, none, opus, Some(opus), Some(3599.0), 62948, 62950, None),
    (Cold, tool_search, opus, Some(opus), Some(600.0), 308616, 308618, Some(ToolSearch)),
    (Growth, image, opus, Some(opus), Some(600.0), 62948, 62950, Some(Image)),
    (Cold, none, opus, Some(opus), Some(300.0), 0, 0, Some(Unknown)),
    (Warm, none, opus, Some(opus), Some(7200.0), 100, 200000, None),
  ] {
    let request = Request {
      kind,
      flags,
      mode: "claude-code",
      model: Some(model),
      last_model: last,
      gap_s: gap,
      read,
      prev_ctx: prev,
    };
    assert_eq!(Config::defaults(Path::new(".")).attribute(&request), cause, "{request:?}");
  }
}
