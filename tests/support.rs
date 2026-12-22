//! What several files of tests set up alike: an engine over a temporary data directory with the alerts it
//! raised, the hook that sounds none, and the siren's key and relations at a stand-in account service.

use std::path::Path;
use std::sync::{Arc, Mutex};

use cache_siren::admission::Account;
use cache_siren::{Alert, AlertHook, Config, DataDir, Engine, Log, Origin};

use crate::siren_server::account::{Account as StandIn, Declaration};

/// The hook of an engine that raises every alert and sounds none.
pub struct Silent;

impl AlertHook for Silent {
  fn alert(&self, _alert: &Alert, _armed: bool) -> Option<bool> {
    Some(false)
  }
}

/// The hook that keeps every alert it is handed.
#[derive(Default)]
pub struct Recorded(pub Mutex<Vec<Alert>>);

impl AlertHook for Recorded {
  fn alert(&self, alert: &Alert, armed: bool) -> Option<bool> {
    self.0.lock().unwrap().push(alert.clone());
    Some(armed)
  }
}

pub struct Fixture {
  pub dir: tempfile::TempDir,
  pub engine: Engine,
  pub alerts: Arc<Recorded>,
}

/// An engine under the default configuration, its data and its log in a temporary directory.
pub fn fixture() -> Fixture {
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

/// The transcript of the session `sid` of the project `app`.
pub fn origin(sid: &str) -> Origin {
  Origin {
    sid: sid.into(),
    project: "app".into(),
    is_agent: false,
    parent: None,
  }
}

/// The siren's account client at `address`, its key stored under `root` as the identity step leaves it.
pub fn keyed_account(address: &str, root: &Path) -> Account {
  std::fs::create_dir_all(root.join("env/identity")).unwrap();
  std::fs::write(root.join("env/identity/cache-siren.token"), "key-siren\n").unwrap();
  Account::new(address, "account-token", root.to_path_buf())
}

/// Declare the relations to the stand-in as the siren does at start, and wait until it holds them.
pub async fn declare(stand_in: &StandIn, account: &Account) -> Declaration {
  account.declare_in_background(|_| {});
  stand_in.declaration().await
}
