//! `bmo-cache-siren mcp`: the harness plugin's MCP server on standard input and output (docs/api.md, The
//! harness plugin). Each tool is a thin call of one route through the service's client; the server lists
//! them and the OpenAPI document states them under `x-tools`, both from the one table here.

use std::sync::Arc;

use bmo_app_mcp::{About, ClientFault, McpTool, Server};
use schemars::generate::{Contract, SchemaGenerator};
use schemars::{JsonSchema, Schema};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::client::{ClientFailure, SirenClient};
use crate::wire::{EventPage, EventQuery, Settings, SettingsPatch, Stats, StatsQuery};

/// The plugin a harness takes the siren in, and the command that starts its MCP server.
pub const PLUGIN: &str = "bmo-cache-siren";
pub const MCP: &str = "bmo-cache-siren mcp";

/// What a harness does first with it, which the server tells a harness when it starts.
pub const ENTRY: &str = "A harness reads how well its own prompt cache is holding with cache_stats and widens \
  or narrows the siren with cache_settings_update.";

/// What a tool's call came to short of the route's answer.
pub type ToolFailure = bmo_app_mcp::ToolFailure<ClientFailure>;

impl ClientFault for ClientFailure {
  fn answered(&self) -> Option<(u16, Option<(Value, &str)>)> {
    match self {
      Self::Answered { status, answer, .. } => {
        let answer = answer.as_ref().map(|answer| (json!(answer.code), answer.error.as_str()));
        Some((*status, answer))
      }
      _ => None,
    }
  }
}

type Call = Box<dyn Fn(&SirenClient, Value) -> Result<Value, ToolFailure> + Send + Sync>;

/// One tool: its name, what it does, the route it calls, its input and output, and the call itself.
pub struct SirenTool {
  pub name: &'static str,
  pub description: &'static str,
  /// The route the tool calls, as its method and path.
  pub route: &'static str,
  input: fn(&mut SchemaGenerator) -> Schema,
  output: fn(&mut SchemaGenerator) -> Schema,
  call: Call,
}

impl SirenTool {
  /// The tool's input, its nested types referred to where `generator` keeps its definitions.
  pub fn input(&self, generator: &mut SchemaGenerator) -> Schema {
    (self.input)(generator)
  }

  /// The tool's output, referred to where `generator` keeps its definitions.
  pub fn output(&self, generator: &mut SchemaGenerator) -> Schema {
    (self.output)(generator)
  }

  /// Calls the tool's route through `client` with the tool's arguments; it waits on the answer.
  pub fn call(&self, client: &SirenClient, arguments: Value) -> Result<Value, ToolFailure> {
    (self.call)(client, arguments)
  }
}

/// A tool whose input is `I` and whose answer is `O`, calling `call` with the arguments read as `I`.
fn tool<I, O, F>(name: &'static str, description: &'static str, route: &'static str, call: F) -> SirenTool
where
  I: DeserializeOwned + JsonSchema,
  O: Serialize + JsonSchema,
  F: Fn(&SirenClient, I) -> Result<O, ClientFailure> + Send + Sync + 'static,
{
  SirenTool {
    name,
    description,
    route,
    input: I::json_schema,
    output: SchemaGenerator::subschema_for::<O>,
    call: Box::new(move |client, arguments| {
      let input = serde_json::from_value::<I>(arguments).map_err(|error| {
        ToolFailure::Arguments(format!("The arguments are not the shape this tool takes: {error}."))
      })?;
      let answer = call(client, input).map_err(ToolFailure::Client)?;
      serde_json::to_value(answer).map_err(|why| ToolFailure::Arguments(why.to_string()))
    }),
  }
}

/// The sums asked of `cache_stats`.
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StatsInput {
  /// Only events at or after this time, in epoch milliseconds; the oldest event held where absent.
  #[serde(default)]
  since: Option<i64>,
  /// Only this session.
  #[serde(default)]
  session_id: Option<String>,
}

/// Nothing: `cache_settings` takes no input.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NoInput {}

/// The settings to change; a field left out or null stays.
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SettingsInput {
  /// Arm the siren (true) or quiet it (false).
  #[serde(default)]
  armed: Option<bool>,
  /// The cache lifetime in milliseconds for a harness the per-harness table does not list.
  #[serde(default)]
  ttl_ms: Option<u64>,
  /// The new tokens that make a cold or growth request red.
  #[serde(default)]
  threshold: Option<u64>,
}

/// The page asked of `cache_events`.
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EventsInput {
  /// An event number: only events after it. The newest events where absent.
  #[serde(default)]
  after: Option<i64>,
  /// 1 to 1000; 100 where absent.
  #[serde(default)]
  limit: Option<u32>,
}

/// Every tool the server lists, in the order the OpenAPI document states them.
pub fn tools() -> Vec<SirenTool> {
  vec![
    tool::<StatsInput, Stats, _>(
      "cache_stats",
      "Cache hits and new tokens by session since a time.",
      "GET /stats",
      |client, asked| {
        client.stats(&StatsQuery {
          since: asked.since,
          session_id: asked.session_id,
        })
      },
    ),
    tool::<NoInput, Settings, _>(
      "cache_settings",
      "The siren's switch, the cache lifetime it assumes and its threshold.",
      "GET /settings",
      |client, _| client.settings(),
    ),
    tool::<SettingsInput, Settings, _>(
      "cache_settings_update",
      "Arm or quiet the siren, or change its lifetime or threshold.",
      "PATCH /settings",
      |client, asked| {
        client.change_settings(&SettingsPatch {
          armed: asked.armed,
          ttl_ms: asked.ttl_ms,
          threshold: asked.threshold,
        })
      },
    ),
    tool::<EventsInput, EventPage, _>(
      "cache_events",
      "The latest usage and siren events, a page after a cursor.",
      "GET /events",
      |client, asked| {
        client.events(&EventQuery {
          after: asked.after,
          limit: asked.limit,
          ..EventQuery::default()
        })
      },
    ),
  ]
}

/// A tool as the server holds it: its call waits on its answer, so it runs where waiting holds up no other
/// session's work.
pub struct Listed(Arc<SirenTool>);

impl McpTool for Listed {
  type Client = SirenClient;

  fn name(&self) -> &'static str {
    self.0.name
  }

  fn description(&self) -> &'static str {
    self.0.description
  }

  fn input(&self, generator: &mut SchemaGenerator) -> Schema {
    self.0.input(generator)
  }

  fn output(&self, generator: &mut SchemaGenerator) -> Schema {
    self.0.output(generator)
  }

  async fn call(&self, client: &SirenClient, arguments: Value) -> Result<Value, Value> {
    let (tool, client) = (Arc::clone(&self.0), client.clone());

    tokio::task::spawn_blocking(move || tool.call(&client, arguments).map_err(|failure| failure.content()))
      .await
      .unwrap_or_else(|why| Err(json!({ "error": why.to_string() })))
  }
}

/// The server over the service the client reaches.
pub fn server(client: SirenClient) -> Server<Listed> {
  let tools = tools().into_iter().map(|tool| Listed(Arc::new(tool))).collect();

  Server::new(about(), client, tools)
}

fn about() -> About {
  About {
    name: "bmo-cache-siren",
    version: crate::VERSION,
    instructions: ENTRY,
    input: || Contract::Deserialize,
    output: || Contract::Deserialize,
    missing: |name| format!("There is no tool {name}."),
  }
}

/// Serve the tools on standard input and output until the harness closes them.
pub async fn serve(client: SirenClient) -> Result<(), String> {
  use rmcp::ServiceExt;
  let running = server(client).serve(rmcp::transport::stdio()).await.map_err(|why| why.to_string())?;
  running.waiting().await.map(|_| ()).map_err(|why| why.to_string())
}
