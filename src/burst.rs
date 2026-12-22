//! The burst window gathered into one line: the real sums of its requests, its owners largest first.

use indexmap::IndexMap;

use crate::wire::SirenPart;

/// One request inside the burst window.
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
  /// Unix seconds of the request.
  pub at: f64,
  pub new: u64,
  pub project: String,
  pub read: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Burst {
  pub new: u64,
  pub read: u64,
  pub req: u64,
  /// Largest new tokens first, so the first project owns the burst; a request with no project is `?`.
  pub parts: Vec<SirenPart>,
}

/// Sum the window's requests by project.
pub fn burst_summary<'a>(recent: impl IntoIterator<Item = &'a Recent>) -> Burst {
  let mut by_project: IndexMap<&str, SirenPart> = IndexMap::new();
  for request in recent {
    let name = if request.project.is_empty() { "?" } else { request.project.as_str() };
    let part = by_project.entry(name).or_insert_with(|| SirenPart {
      project_name: name.into(),
      new_token_count: 0,
      cached_token_count: 0,
      request_count: 0,
    });
    part.new_token_count += request.new;
    part.cached_token_count += request.read;
    part.request_count += 1;
  }
  let mut parts: Vec<SirenPart> = by_project.into_values().collect();
  parts.sort_by_key(|part| std::cmp::Reverse(part.new_token_count));
  Burst {
    new: parts.iter().map(|part| part.new_token_count).sum(),
    read: parts.iter().map(|part| part.cached_token_count).sum(),
    req: parts.iter().map(|part| part.request_count).sum(),
    parts,
  }
}
