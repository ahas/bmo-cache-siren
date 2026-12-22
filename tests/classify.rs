//! How `<synthetic>` lines are classified.

use cache_siren::{Kind, Level};
use serde_json::{Value, json};

use crate::support::{fixture, origin};

/// One `<synthetic>` assistant line as the CLI leaves it in a transcript.
fn synthetic(text: &str, is_api_error: bool, ts: &str) -> Value {
  json!({
    "type": "assistant",
    "timestamp": ts,
    "isApiErrorMessage": is_api_error,
    "cwd": "/srv/app",
    "message": {
      "id": null,
      "model": "<synthetic>",
      "role": "assistant",
      "content": [{"type": "text", "text": text}],
      "usage": {"input_tokens": 0, "output_tokens": 0,
                "cache_creation_input_tokens": 0, "cache_read_input_tokens": 0},
    },
  })
}

const AT: &str = "2026-01-01T00:00:00.000Z";

#[test]
fn a_synthetic_line_is_a_notice_a_limit_or_an_error() {
  for (text, is_api_error, kind, level) in [
    ("No response requested.", false, Kind::Notice, Level::Info),
    (
      "API Error: 529 Overloaded. This is a server-side issue, usually temporary — try again in a moment.",
      true,
      Kind::Error,
      Level::Yellow,
    ),
    ("You've hit your session limit · resets 8:10pm (UTC)", true, Kind::Quota, Level::Yellow),
    ("You've hit your weekly limit · resets 6am (UTC)", true, Kind::Quota, Level::Yellow),
    (
      "You've hit your monthly spend limit · raise it at claude.ai/settings/usage",
      true,
      Kind::Quota,
      Level::Yellow,
    ),
    ("Not logged in · Please run /login", true, Kind::Error, Level::Yellow),
  ] {
    let usage = fixture()
      .engine
      .handle(&synthetic(text, is_api_error, AT), &origin("s1"))
      .expect("the line makes a Usage");

    assert_eq!((usage.kind, usage.level), (kind, level), "{text}");
    if kind == Kind::Notice {
      assert_eq!(usage.note, text);
    }
  }
}

#[test]
fn a_notice_does_not_swallow_the_error_that_follows_it() {
  let fixture = fixture();
  fixture.engine.handle(&synthetic("No response requested.", false, AT), &origin("s1"));
  let text = "API Error: Connection lost mid-response. The response above may be incomplete.";
  let event = fixture.engine.handle(&synthetic(text, true, "2026-01-01T00:00:30.000Z"), &origin("s1"));

  assert_eq!(event.map(|event| event.kind), Some(Kind::Error));
}
