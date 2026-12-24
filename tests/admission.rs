//! Who may call the siren: its `relations.toml` read and declared under its key, a key admitted by the relation
//! its unit holds, the token still taken, the pages opened from the siren's own lines, and nothing let through
//! where the account service cannot be asked.

use crate::siren_server::SirenServer;
use crate::siren_server::account::Account as StandIn;
use crate::support::{declare, keyed_account};

use axum::http::Method;
use bmo_chain::opens_to_anyone;
use cache_siren::admission::{Admission, designed, need_of};
use serde_json::{Value, json};

const OBJECT_RELATIONS: [&str; 6] = ["owner", "editor", "viewer", "member", "admin", "act_for"];
const KIND_RELATIONS: [&str; 4] = ["viewer", "editor", "member", "act_for"];

/// The siren admitting by the account service at `address`, whose key is stored in `root`.
fn admitting(address: &str, root: &std::path::Path) -> Admission {
  // The unit's key stands before the service starts, as the identity step makes it.
  Admission::new(Some(keyed_account(address, root)), designed().unwrap())
}

async fn status(server: &SirenServer, path: &str, bearer: Option<&str>) -> (u16, Value) {
  let mut request = server.bare(path);
  if let Some(bearer) = bearer {
    request = request.bearer_auth(bearer);
  }
  let answer = request.send().await.unwrap();
  let code = answer.status().as_u16();
  (code, answer.json().await.unwrap_or(Value::Null))
}

#[test]
fn every_line_stands_inside_the_sirens_namespace_with_a_subject_the_account_service_takes() {
  let lines = designed().expect("the relations read");
  assert!(!lines.is_empty());
  for line in &lines {
    // What it asks on another's object the account service judges (bmo-app-sdk's docs/attach.md).
    if !line.object.starts_with("cache-siren/") {
      assert_eq!(line.subject, "service:cache-siren", "{}", line.object);
      continue;
    }
    assert!(line.object.starts_with("cache-siren/"), "{} is outside the namespace", line.object);
    assert!(!line.why.trim().is_empty(), "{} has no why", line.object);
    assert!(OBJECT_RELATIONS.contains(&line.relation.as_str()), "{} is no relation", line.relation);
    let subject = line.subject.as_str();
    let allowed = subject.starts_with("service:")
      || subject.starts_with("cache-siren/")
      || ["public:anyone", "user:*", "system:root"].contains(&subject);
    assert!(allowed, "{subject} is no subject a unit may declare");
    if line.object.ends_with(":*") {
      assert!(KIND_RELATIONS.contains(&line.relation.as_str()), "{} on a whole kind", line.relation);
    }
  }
}

#[test]
fn only_the_pages_are_given_to_everyone() {
  let lines = designed().unwrap();
  for path in ["/", "/demo", "/asset/siren_on.png"] {
    let need = need_of(&Method::GET, path);
    assert!(opens_to_anyone(&lines, need.relation, need.object), "{path} is not open");
  }
  for (method, path) in [
    (Method::GET, "/health"),
    (Method::GET, "/events"),
    (Method::POST, "/events"),
    (Method::GET, "/stats"),
    (Method::GET, "/settings"),
    (Method::PATCH, "/settings"),
    (Method::POST, "/siren-tests"),
  ] {
    let need = need_of(&method, path);
    assert!(!opens_to_anyone(&lines, need.relation, need.object), "{method} {path} is open");
  }
}

#[test]
fn every_api_route_but_the_siren_tests_asks_an_object_the_lines_give_to_someone() {
  let lines = designed().unwrap();
  for (method, path) in [
    (Method::GET, "/health"),
    (Method::GET, "/events"),
    (Method::POST, "/events"),
    (Method::GET, "/stats"),
    (Method::GET, "/settings"),
    (Method::PATCH, "/settings"),
  ] {
    let need = need_of(&method, path);
    let kind = need.object.rsplit_once(':').map(|(kind, _)| format!("{kind}:*")).unwrap();
    let given = lines.iter().any(|line| {
      (line.object == kind || line.object == need.object)
        && (line.relation == need.relation || (need.relation == "viewer" && line.relation == "editor"))
    });
    assert!(given, "{method} {path} asks {} on {}, which no line gives", need.relation, need.object);
  }
}

#[tokio::test]
async fn the_siren_declares_its_relations_under_its_key() {
  let account = StandIn::stand(&[]).await;
  let root = tempfile::tempdir().unwrap();
  let declared = declare(&account, &keyed_account(&account.address, root.path())).await;
  assert_eq!(declared.key, "key-siren");
  assert_eq!(declared.bearer, "Bearer account-token");
  let own: Vec<Value> = designed()
    .unwrap()
    .into_iter()
    .map(|line| json!({ "subject": line.subject, "relation": line.relation, "object": line.object, "why": line.why }))
    .collect();
  assert_eq!(declared.lines, own);
}

#[tokio::test]
async fn a_key_is_admitted_by_the_relation_its_unit_declared_and_refused_without_it() {
  let account =
    StandIn::stand(&[("key-web", "web"), ("key-other", "agent-a"), ("key-siren", "cache-siren")]).await;
  let root = tempfile::tempdir().unwrap();
  let server = SirenServer::start_admitting(None, admitting(&account.address, root.path())).await;
  // The relations are declared as the siren starts; a declaration made by hand stands in for that here.
  declare(&account, &keyed_account(&account.address, root.path())).await;

  assert_eq!(
    status(&server, "/stats", Some("key-web")).await.0,
    200,
    "a unit holding viewer on the events"
  );
  assert_eq!(status(&server, "/settings", Some("key-web")).await.0, 200);
  let (code, said) = status(&server, "/health", Some("key-web")).await;
  assert_eq!(
    (code, said["code"].as_str()),
    (403, Some("forbidden")),
    "the console has no line on the health"
  );
  let (code, said) = status(&server, "/stats", Some("key-unknown")).await;
  assert_eq!((code, said["code"].as_str()), (403, Some("forbidden")), "a key no unit owns");
  let (code, said) = status(&server, "/stats", Some("key-other")).await;
  assert_eq!((code, said["code"].as_str()), (403, Some("forbidden")), "a unit holding no relation");
  let (code, said) = status(&server, "/stats", None).await;
  assert_eq!((code, said["code"].as_str()), (401, Some("unauthorized")), "no credential at all");
  assert_eq!(status(&server, "/stats?access_token=key-web", None).await.0, 200, "a key in the query");
  let (code, said) = server.post("/events", &json!({})).await;
  assert_eq!((code, said["code"].as_str()), (400, Some("bad-request")), "the token still posts");

  assert!(
    account.checks().iter().all(|check| check["askedUnder"] == "key-siren"),
    "every check names the unit asking under its key"
  );

  let asked: Vec<(Value, Value, Value)> = account
    .checks()
    .into_iter()
    .map(|check| (check["key"].clone(), check["relation"].clone(), check["object"].clone()))
    .collect();
  assert_eq!(
    asked,
    [
      (json!("key-web"), json!("viewer"), json!("cache-siren/event:all")),
      (json!("key-web"), json!("viewer"), json!("cache-siren/settings:all")),
      (json!("key-web"), json!("viewer"), json!("cache-siren/health:root")),
      (json!("key-unknown"), json!("viewer"), json!("cache-siren/event:all")),
      (json!("key-other"), json!("viewer"), json!("cache-siren/event:all")),
      (json!("key-web"), json!("viewer"), json!("cache-siren/event:all")),
    ]
  );
}

#[tokio::test]
async fn the_token_and_the_pages_need_no_account_service() {
  let account = StandIn::stand(&[]).await;
  let root = tempfile::tempdir().unwrap();
  let server = SirenServer::start_admitting(None, admitting(&account.address, root.path())).await;
  assert_eq!(status(&server, "/stats", Some("test-token")).await.0, 200);
  let page = server.bare("/").send().await.unwrap();
  assert_eq!(page.status(), 200, "the page opens from the siren's own line");
  assert_eq!(account.checks(), Vec::<Value>::new());
}

#[tokio::test]
async fn nothing_is_let_through_where_the_account_service_does_not_answer() {
  let root = tempfile::tempdir().unwrap();
  let server = SirenServer::start_admitting(None, admitting("http://127.0.0.1:1", root.path())).await;
  let (code, said) = status(&server, "/stats", Some("key-web")).await;
  assert_eq!((code, said["code"].as_str()), (503, Some("not-ready")));
  assert_eq!(
    status(&server, "/stats", Some("test-token")).await.0,
    200,
    "the token needs no account service"
  );
}

#[tokio::test]
async fn a_call_made_for_a_screen_reaches_the_screens_reads_alone() {
  let server = SirenServer::start(None).await;
  let screen =
    |method: Method, path: &str| server.request(method, path).header("owner-role", "administrator").send();

  assert_eq!(screen(Method::GET, "/stats").await.unwrap().status(), 200);
  let settings: Value = screen(Method::GET, "/settings").await.unwrap().json().await.unwrap();
  let shown: Vec<&str> = settings.as_object().unwrap().keys().map(String::as_str).collect();
  assert!(shown.iter().all(|field| ["armed", "ttlMs", "threshold"].contains(field)), "{shown:?}");
  assert_eq!(screen(Method::GET, "/events").await.unwrap().status(), 200);
  assert_eq!(screen(Method::GET, "/health").await.unwrap().status(), 403);
  assert_eq!(screen(Method::POST, "/siren-tests").await.unwrap().status(), 403);
}
