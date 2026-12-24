//! Who may call the siren's API (docs/api.md, Access): its own token, which every route takes, and the key
//! of a unit, whose relation the account service answers. Where the siren's own lines give a route to
//! everyone, as they give the pages, it is opened from them with no one asked.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::http::{HeaderMap, Method};
use bmo_chain::{Chain, Designed, identity_key, opens_to_anyone, read_designed};

use crate::attach;

use crate::config::Config;
use crate::paths::home;

/// The namespace of the siren's objects and of its key.
pub const NAMESPACE: &str = "cache-siren";

/// What the console holds to be answered the console face.
pub const CONSOLE: Need = Need {
  relation: "editor",
  object: "cache-siren/console:root",
};

/// The header a console says the signed-in login's role in, on every call it relays for a screen.
const OWNER_ROLE: &str = "owner-role";

/// Whether a console makes this call for a signed-in login, under its key or the siren's token alike.
pub fn from_screen(headers: &HeaderMap) -> bool {
  headers.contains_key(OWNER_ROLE)
}

/// Whether the screen calls this route. The screen only reads, so a call from it reaches these reads alone.
pub fn screen_route(method: &Method, path: &str) -> bool {
  (method == Method::GET || method == Method::HEAD) && matches!(path, "/events" | "/stats" | "/settings")
}

/// The relations the siren's design holds, compiled in.
const RELATIONS: &str = include_str!("../relations.toml");

// How long one call to the account service waits, and how long a declaration waits before it asks again.
const ASK_WAIT: Duration = Duration::from_secs(10);
const DECLARE_PAUSE: Duration = Duration::from_secs(5);

/// The relations of the siren's `relations.toml`.
pub fn designed() -> Result<Vec<Designed>, String> {
  read_designed(RELATIONS)
}

/// The platform's data root, whose `env/identity` folder holds the units' keys: the one the config names, else
/// `BMO_DATA_DIR`, else the deployment's own under the home.
pub fn platform_data_root(configured: &str) -> PathBuf {
  let root = configured.trim();
  if !root.is_empty() {
    PathBuf::from(root)
  } else if let Some(root) = std::env::var_os("BMO_DATA_DIR").filter(|root| !root.is_empty()) {
    PathBuf::from(root)
  } else {
    home().join(".local/share/bmo/data")
  }
}

/// The account service the siren declares to and asks.
#[derive(Clone)]
pub struct Account {
  chain: Chain,
  address: String,
  token: String,
  data_root: PathBuf,
}

impl Account {
  pub fn new(address: &str, token: &str, data_root: PathBuf) -> Self {
    Self {
      chain: Chain::new(address, token, NAMESPACE, ASK_WAIT)
        .keyed(identity_key(&data_root, NAMESPACE).ok()),
      address: address.to_owned(),
      token: token.to_owned(),
      data_root,
    }
  }

  /// The account service the config names, asked with the token its file holds; none where no address is
  /// named, and an error where one is and the token cannot be read.
  pub fn of(config: &Config) -> Result<Option<Self>, String> {
    let address = config.account_url.trim();
    if address.is_empty() {
      return Ok(None);
    }
    let file = config.account_token_file.trim();
    if file.is_empty() {
      return Err("account_url is set and account_token_file names no token file".into());
    }
    let token = std::fs::read_to_string(file)
      .map_err(|why| format!("the account service's token {file} cannot be read: {why}"))?;
    if token.trim().is_empty() {
      return Err(format!("the account service's token {file} is empty"));
    }
    Ok(Some(Self::new(address, token.trim(), platform_data_root(&config.platform_data_root))))
  }

  /// The attachment of a siren listening at `listening`, stated in the background; a failure is returned once to
  /// `said`.
  pub fn attach_in_background(&self, listening: SocketAddr, said: impl Fn(String) + Send + 'static) {
    let account = self.clone();
    tokio::spawn(async move {
      let stated = match identity_key(&account.data_root, NAMESPACE) {
        Ok(key) => attach::announce(&account.address, &account.token, &key, listening, DECLARE_PAUSE).await,
        Err(why) => Err(why),
      };
      if let Err(why) = stated {
        said(format!("the attachment was not stated: {why}"));
      }
    });
  }

  /// The siren's declaration made in the background: its key read from the platform's data root, the relations
  /// sent as soon as the account service answers, and a refusal returned once, after which it is not asked
  /// again. The daemon's start waits for none of it; `said` is told each outcome.
  pub fn declare_in_background(&self, said: impl Fn(String) + Send + 'static) {
    let account = self.clone();
    tokio::spawn(async move {
      let relations = match designed() {
        Ok(relations) => relations,
        Err(why) => return said(format!("no relation is declared: {why}")),
      };
      let key = match identity_key(&account.data_root, NAMESPACE) {
        Ok(key) => key,
        Err(why) => return said(format!("no relation is declared: {why}")),
      };
      match account.chain.declare_when_answered(&key, &relations, DECLARE_PAUSE).await {
        Ok(()) => said(format!("{} relations declared to the account service", relations.len())),
        Err(why) => said(format!("the relations were not declared: {why}")),
      }
    });
  }
}

/// What a route asks of the caller: a relation on an object of the siren's namespace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Need {
  pub relation: &'static str,
  pub object: &'static str,
}

/// What a route needs: a read the `viewer` relation and any other method `editor`, on the object of the kind the
/// path names. A path no route answers asks as a read of the events does.
pub fn need_of(method: &Method, path: &str) -> Need {
  let relation = if method == Method::GET || method == Method::HEAD { "viewer" } else { "editor" };
  let object = match path.trim_start_matches('/').split('/').next().unwrap_or_default() {
    "" | "demo" | "asset" => "cache-siren/page:all",
    "health" => "cache-siren/health:root",
    "settings" => "cache-siren/settings:all",
    "siren-tests" => "cache-siren/siren:all",
    _ => "cache-siren/event:all",
  };
  Need { relation, object }
}

/// Why a call is not admitted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Denial {
  /// A token that is not the siren's and no account service to take it as a key: 401.
  Unauthorized,
  /// A key the account service does not know, or one that does not hold the relation: 403.
  Forbidden,
  /// The account service did not answer, so nothing is allowed: 503.
  Unchecked(String),
}

/// What admits a call beside the siren's token: its own lines, and the account service where one is named.
#[derive(Clone)]
pub struct Admission {
  account: Option<Account>,
  designed: Arc<Vec<Designed>>,
}

impl Admission {
  pub fn new(account: Option<Account>, designed: Vec<Designed>) -> Self {
    Self {
      account,
      designed: Arc::new(designed),
    }
  }

  /// Whether the siren's own lines give the route to everyone.
  pub fn is_open(&self, need: Need) -> bool {
    opens_to_anyone(&self.designed, need.relation, need.object)
  }

  /// Whether the unit behind `key` holds the relation the route asks.
  pub async fn admit_key(&self, key: &str, need: Need) -> Result<(), Denial> {
    let Some(account) = &self.account else {
      return Err(Denial::Unauthorized);
    };
    match account.chain.check_caller(key, need.relation, need.object, None).await {
      Ok(verdict) if verdict.holds => Ok(()),
      Ok(_) => Err(Denial::Forbidden),
      Err(why) => Err(Denial::Unchecked(why)),
    }
  }
}
