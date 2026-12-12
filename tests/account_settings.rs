//! The deployment's `account-settings` step run against a config an earlier release left (testbed.toml).

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use toml::Table;

fn step() -> String {
  let declaration: Table = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("testbed.toml"))
    .unwrap()
    .parse()
    .unwrap();
  let steps = declaration["deploy"]["step"].as_array().unwrap();
  let step = steps.iter().find(|step| step["id"].as_str() == Some("account-settings")).unwrap();

  step["command"].as_str().unwrap().to_owned()
}

/// The step run from a release folder holding the built binary.
fn run(home: &Path) {
  let release = home.join("release");
  if !release.exists() {
    fs::create_dir_all(release.join("bin")).unwrap();
    symlink(env!("CARGO_BIN_EXE_bmo-cache-siren"), release.join("bin/bmo-cache-siren")).unwrap();
  }
  let ran = Command::new("sh")
    .args(["-c", &step()])
    .current_dir(release)
    .env("HOME", home)
    .env_remove("BMO_DATA_DIR")
    .env_remove("CACHE_SIREN_CONFIG")
    .output()
    .unwrap();
  assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
}

/// A home holding the siren's config as `config`, and the console's address and token.
fn home(config: &str) -> (tempfile::TempDir, PathBuf) {
  let home = tempfile::tempdir().unwrap();
  let env = home.path().join(".local/share/bmo/data/env");
  let data = home.path().join(".local/share/bmo-cache-siren/data");
  fs::create_dir_all(&env).unwrap();
  fs::create_dir_all(&data).unwrap();
  fs::write(env.join("web.env"), "WEB_ADDRESS=http://127.0.0.1:4300\n").unwrap();
  fs::write(env.join("web.token"), "token-a").unwrap();
  fs::write(data.join("config.json"), config).unwrap();
  let file = data.join("config.json");
  (home, file)
}

fn read(file: &Path) -> Value {
  serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
}

#[test]
fn a_config_without_the_account_service_is_given_it_and_keeps_its_other_keys() {
  for config in [r#"{"port": 9123}"#, r#"{"port": 9123, "account_url": "", "account_token_file": ""}"#] {
    let (home, file) = home(config);
    let data_root = home.path().join(".local/share/bmo/data");

    run(home.path());
    let filled = read(&file);
    assert_eq!(filled["port"], json!(9123));
    assert_eq!(filled["account_url"], json!("http://127.0.0.1:4300"));
    assert_eq!(filled["account_token_file"], json!(data_root.join("env/web.token")));
    assert_eq!(filled["platform_data_root"], json!(data_root));

    let text = fs::read_to_string(&file).unwrap();
    run(home.path());
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
  }
}

#[test]
fn an_account_service_already_named_is_left_as_it_is() {
  let held = r#"{"account_url": "http://127.0.0.1:9", "account_token_file": "/kept", "platform_data_root": "/kept"}"#;
  let (home, file) = home(held);

  run(home.path());
  assert_eq!(fs::read_to_string(&file).unwrap(), held);
}

#[test]
fn a_config_stands_as_it_was_where_the_console_names_no_address() {
  let (home, file) = home(r#"{"port": 9123}"#);
  fs::remove_file(home.path().join(".local/share/bmo/data/env/web.env")).unwrap();

  run(home.path());
  assert_eq!(fs::read_to_string(&file).unwrap(), r#"{"port": 9123}"#);
}
