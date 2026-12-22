//! What a request costs: a listed Claude model at its rates, a Claude model the table lacks unpriced, a
//! local backend only where the line names it, and a line with no model without one.

use std::sync::{Arc, Mutex};

use cache_siren::siren::spoken;
use cache_siren::wire::Usage;
use cache_siren::{Alert, AlertHook, Backend, Config, DataDir, Engine, Kind, Level, Log, Origin};
use serde_json::{Value, json};

#[derive(Default)]
struct Recorded(Mutex<Vec<Alert>>);

impl AlertHook for Recorded {
  fn alert(&self, alert: &Alert, armed: bool) -> Option<bool> {
    self.0.lock().unwrap().push(alert.clone());
    Some(armed)
  }
}

struct Fixture {
  dir: tempfile::TempDir,
  engine: Engine,
  alerts: Arc<Recorded>,
}

fn fixture() -> Fixture {
  let dir = tempfile::tempdir().unwrap();
  let log = Arc::new(Log::new(dir.path().join("cache-siren.log"), true));
  let alerts = Arc::new(Recorded::default());
  let engine =
    Engine::new(Config::defaults(dir.path()), DataDir::new(dir.path()), log, alerts.clone()).unwrap();
  Fixture {
    dir,
    engine,
    alerts,
  }
}

fn origin() -> Origin {
  Origin {
    sid: "s1".into(),
    project: "app".into(),
    is_agent: false,
    parent: None,
  }
}

fn request(id: &str, model: Option<&str>, backend: Option<&str>, input: u64) -> Value {
  let mut message = json!({"id": id, "content": [],
    "usage": {"input_tokens": input, "cache_creation_input_tokens": 0,
              "cache_read_input_tokens": 0, "output_tokens": 10}});
  if let Some(model) = model {
    message["model"] = json!(model);
  }
  let mut line = json!({"type": "assistant", "timestamp": "2026-01-01T09:00:00.000Z", "message": message});
  if let Some(backend) = backend {
    line["backend"] = json!(backend);
  }
  line
}

fn read(fixture: &Fixture, line: Value) -> Usage {
  fixture.engine.handle(&line, &origin()).expect("the line makes a Usage")
}

fn log_text(fixture: &Fixture) -> String {
  std::fs::read_to_string(fixture.dir.path().join("cache-siren.log")).unwrap_or_default()
}

#[test]
fn a_listed_claude_model_is_priced_at_its_rates() {
  let fixture = fixture();
  let usage = read(&fixture, request("m1", Some("claude-opus-5"), None, 150_000));
  assert_eq!((usage.backend, usage.cost_usd, usage.unpriced), (Backend::Anthropic, Some(0.75), false));
}

#[test]
fn a_claude_model_the_table_lacks_is_unpriced_names_its_model_and_is_logged_once() {
  let fixture = fixture();
  let first = read(&fixture, request("m1", Some("claude-x"), None, 50_000));
  assert_eq!(
    (first.backend, first.cost_usd, first.unpriced, first.model_name.as_deref()),
    (Backend::Anthropic, None, true, Some("claude-x"))
  );
  let cold = read(&fixture, request("m2", Some("claude-x"), None, 150_000));
  assert_eq!((cold.kind, cold.level), (Kind::Cold, Level::Red), "unpriced is not held to yellow");
  fixture.engine.record_usage(first, false);
  fixture.engine.record_usage(cold, false);

  let logged = log_text(&fixture)
    .lines()
    .filter(|line| line.contains("unpriced model claude-x"))
    .count();
  assert_eq!(logged, 1, "one log line for the model");
  let alerts = fixture.alerts.0.lock().unwrap();
  assert_eq!(alerts[0].unpriced_model.as_deref(), Some("claude-x"));
  assert!(spoken(&alerts[0]).contains("claude-x"), "{}", spoken(&alerts[0]));
}

#[test]
fn a_model_that_is_not_claude_is_local_only_where_the_line_says_so() {
  let fixture = fixture();
  read(&fixture, request("m1", Some("qwen-local"), None, 100));
  let unnamed = read(&fixture, request("m2", Some("qwen-local"), None, 150_000));
  assert_eq!(
    (unnamed.backend, unnamed.cost_usd, unnamed.unpriced, unnamed.level),
    (Backend::Unknown, None, true, Level::Red)
  );

  let other = DataDir::new(fixture.dir.path().join("other"));
  let log = Arc::new(Log::new(other.log(), true));
  let engine =
    Engine::new(Config::defaults(fixture.dir.path()), other, log, Arc::new(Recorded::default())).unwrap();
  engine.handle(&request("m1", Some("qwen-local"), Some("local"), 100), &origin());
  let named = engine
    .handle(&request("m2", Some("qwen-local"), Some("local"), 150_000), &origin())
    .unwrap();
  assert_eq!(
    (named.backend, named.cost_usd, named.unpriced, named.level),
    (Backend::Local, Some(0.0), false, Level::Yellow),
    "a named local backend bills nothing and never sounds"
  );
}

#[test]
fn a_line_with_no_model_stays_without_one() {
  let fixture = fixture();
  let nameless = read(&fixture, request("m1", None, None, 100));
  assert_eq!(
    (nameless.model_name.as_deref(), nameless.model_label.as_str(), nameless.unpriced),
    (None, "?", true)
  );

  read(&fixture, request("m2", Some("claude-opus-5"), None, 100));
  let compact = read(&fixture, json!({"type": "system", "subtype": "compact_boundary"}));
  assert_eq!(
    (compact.kind, compact.model_name.as_deref(), compact.unpriced, compact.cost_usd),
    (Kind::Compact, None, false, Some(0.0)),
    "the previous line's model is not lent to it"
  );
  let refusal = read(&fixture, json!({"type": "system", "subtype": "model_refusal_fallback"}));
  assert_eq!((refusal.kind, refusal.model_name.as_deref()), (Kind::Refusal, None));
  let synthetic = read(
    &fixture,
    json!({"type": "assistant", "isApiErrorMessage": true,
           "message": {"model": "<synthetic>", "content": [{"type": "text", "text": "API Error: 500"}]}}),
  );
  assert_eq!(synthetic.model_name.as_deref(), Some("<synthetic>"), "its own model, not the last one");
}
