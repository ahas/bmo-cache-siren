//! What a call a console makes for a screen is answered (`docs/api.md`, 「The console face」): the screen's reads
//! alone, each cut to the fields the screen draws.

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use crate::admission::{from_screen, screen_route};

fn refused(why: &str) -> Response {
  (StatusCode::FORBIDDEN, axum::Json(json!({ "code": "forbidden", "error": why }))).into_response()
}

fn keep(value: &mut Value, fields: &[&str]) {
  if let Some(object) = value.as_object_mut() {
    object.retain(|field, _| fields.contains(&field.as_str()));
  }
}

fn narrow(path: &str, value: &mut Value) {
  match path {
    "/settings" => keep(value, &["armed", "ttlMs", "threshold"]),
    "/stats" => {
      keep(value, &["since", "sirenCount", "sessions"]);
      for session in value["sessions"].as_array_mut().into_iter().flatten() {
        keep(session, &["lastAt", "newTokenCount", "cachedTokenCount", "coldCount"]);
      }
    }
    _ => {
      keep(value, &["items", "more"]);
      for event in value["items"].as_array_mut().into_iter().flatten() {
        keep(event, &["id", "kind", "at", "data"]);
        keep(
          &mut event["data"],
          &[
            "sessionId",
            "modelName",
            "at",
            "harnessName",
            "kind",
            "level",
            "note",
            "newTokenCount",
            "cachedTokenCount",
            "projectName",
            "directoryName",
          ],
        );
      }
    }
  }
}

pub async fn screened(request: Request, next: Next) -> Response {
  if !from_screen(request.headers()) {
    return next.run(request).await;
  }
  let path = request.uri().path().to_owned();
  // The screen reads the events as a page; the stream is not narrowed, so no screen holds it.
  let paged = path != "/events"
    || request
      .headers()
      .get(header::ACCEPT)
      .and_then(|value| value.to_str().ok())
      .is_some_and(|accept| accept.contains("application/json"));
  if !screen_route(request.method(), &path) || !paged {
    return refused("No screen calls this route.");
  }
  let (mut head, body) = next.run(request).await.into_parts();
  if !head.status.is_success() {
    return Response::from_parts(head, body);
  }
  let read = to_bytes(body, usize::MAX)
    .await
    .ok()
    .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
  let Some(mut value) = read else {
    return refused("The answer does not read.");
  };
  narrow(&path, &mut value);
  head.headers.remove(header::CONTENT_LENGTH);
  Response::from_parts(head, Body::from(value.to_string()))
}
