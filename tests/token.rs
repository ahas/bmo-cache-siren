//! The token file (docs/api.md, Access): a token the daemon makes carries the platform's credential prefix
//! before its random hex, and a token written before the prefix is still the one read.

use std::fs;

use cache_siren::token::{TOKEN_PREFIX, read_or_make_token};

/// Whether `token` has the shape a secret scan's `sk-key` finds: `sk-` and at least 20 characters of
/// letters, digits, `_` and `-`. The repository takes no crate of another, so the shape is held here.
fn found_as_sk_key(token: &str) -> bool {
  token.strip_prefix("sk-").is_some_and(|rest| {
    rest.len() >= 20
      && rest.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
  })
}

#[test]
fn a_new_token_is_the_prefix_and_64_random_hex_digits_found_as_an_sk_key() {
  let dir = tempfile::tempdir().unwrap();
  let path = dir.path().join("token");

  let token = read_or_make_token(&path).unwrap();
  let hex = token.strip_prefix(TOKEN_PREFIX).unwrap_or_else(|| panic!("{token} lacks the prefix"));

  assert_eq!(TOKEN_PREFIX, "sk-bmo-");
  assert_eq!(hex.len(), 64);
  assert!(hex.bytes().all(|byte| byte.is_ascii_hexdigit()));
  assert!(found_as_sk_key(&token));
  assert_eq!(fs::read_to_string(&path).unwrap(), format!("{token}\n"));
  assert_ne!(read_or_make_token(&dir.path().join("another")).unwrap(), token);
}

#[test]
fn a_token_written_before_the_prefix_is_read_as_it_stands() {
  let dir = tempfile::tempdir().unwrap();
  let path = dir.path().join("token");
  let bare = "a1".repeat(32);
  fs::write(&path, format!("{bare}\n")).unwrap();

  assert_eq!(read_or_make_token(&path).unwrap(), bare);
  assert_eq!(fs::read_to_string(&path).unwrap(), format!("{bare}\n"));
}
