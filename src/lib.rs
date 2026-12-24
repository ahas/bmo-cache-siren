//! bmo-cache-siren: a live watch of prompt-cache hits and new tokens per model request, sounding a siren
//! when new tokens jump. `docs/api.md` states every route, the client, the command and the harness plugin,
//! `docs/configuration.md` every key.

pub mod account_settings;
pub mod admission;
pub mod attach;
mod attribution;
pub mod background;
mod burst;
pub mod cli;
pub mod client;
mod clock;
pub mod config;
pub mod console;
mod data_dir;
mod engine;
mod files;
mod level;
mod log;
pub mod mcp;
mod models;
pub mod openapi;
pub mod paths;
mod posted;
mod projects;
pub mod screen;
mod server;
mod session;
pub mod siren;
mod text;
pub mod token;
mod transcript;
pub mod wire;

pub use attribution::{Cause, Flags, Kind, Request};
pub use burst::{Recent, burst_summary};
pub use config::{Config, load_config};
pub use data_dir::DataDir;
pub use engine::{Alert, AlertHook, Engine, load_window};
pub use level::Level;
pub use log::Log;
pub use models::Backend;
pub use server::{App, router};
pub use transcript::Origin;

/// The version the siren's health, its MCP server and its command name: the set's version the build was
/// made at, which the testbed hands the build as `BMO_VERSION`, else the manifest's placeholder (bmo-chat's
/// `docs/conventions.md`, 「Versions」).
pub const VERSION: &str = match option_env!("BMO_VERSION") {
  Some(version) => version,
  None => env!("CARGO_PKG_VERSION"),
};
