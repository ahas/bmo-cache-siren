//! The account service named in a config an earlier release left: each missing key filled, a set one kept.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde_json::{Map, Value};

use crate::config::persist_config;

/// Fills the account service's keys the config lacks from the data root, and says each thing done or left.
pub fn fill(config: &Path, data_root: &Path) -> Result<Vec<String>, String> {
  let shown = config.display();
  let text = match fs::read_to_string(config) {
    Ok(text) => text,
    Err(why) if why.kind() == ErrorKind::NotFound => {
      return Ok(vec![format!("no config stands at {shown}")]);
    }
    Err(why) => return Err(format!("the config {shown} cannot be read: {why}")),
  };
  let held: Map<String, Value> =
    serde_json::from_str(&text).map_err(|why| format!("the config {shown} is no JSON object: {why}"))?;
  // The daemon writes an unset key as the empty string.
  let unset = |key: &str| held.get(key).is_none_or(|value| value.as_str() == Some(""));
  let token_file = data_root.join("env/web.token");
  let token = fs::metadata(&token_file).is_ok_and(|file| file.len() > 0);
  let mut updates = Map::new();

  if unset("account_url") {
    let Some(address) = web_address(data_root) else {
      return Ok(vec!["account_url is left unset: env/web.env names no WEB_ADDRESS".into()]);
    };
    if unset("account_token_file") && !token {
      return Ok(vec!["account_url is left unset: env/web.token holds no token".into()]);
    }
    updates.insert("account_url".into(), address.into());
  }
  if unset("account_token_file") && token {
    updates.insert("account_token_file".into(), token_file.display().to_string().into());
  }
  if unset("platform_data_root") {
    updates.insert("platform_data_root".into(), data_root.display().to_string().into());
  }
  if updates.is_empty() {
    return Ok(Vec::new());
  }
  persist_config(config, &updates).map_err(|why| format!("the config {shown} cannot be written: {why}"))?;
  Ok(updates.keys().map(|key| format!("{key} is added to {shown}")).collect())
}

/// The account service's address as the console's env file under the data root gives it.
fn web_address(data_root: &Path) -> Option<String> {
  let text = fs::read_to_string(data_root.join("env/web.env")).ok()?;
  let (_, value) = text
    .lines()
    .rev()
    .filter_map(|line| line.split_once('='))
    .find(|(key, _)| key.trim() == "WEB_ADDRESS")?;
  Some(value.trim().to_owned()).filter(|address| !address.is_empty())
}
