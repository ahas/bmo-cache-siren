//! What holds for the whole checkout: no file but the README's translations and the console bundle's Korean
//! words holds Korean.

use std::fs;
use std::path::{Path, PathBuf};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// Folders holding version control, build output, not files of the repository.
const UNGUARDED_DIRS: [&str; 7] = [".git", "target", "dist", ".build", "node_modules", ".nuxt", ".output"];

/// Hangul Jamo, Compatibility Jamo, Jamo Extended-A, Syllables and Jamo Extended-B, by code point.
const HANGUL: [(u32, u32); 5] =
  [(0x1100, 0x11FF), (0x3130, 0x318F), (0xA960, 0xA97F), (0xAC00, 0xD7AF), (0xD7B0, 0xD7FF)];

fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
  for entry in fs::read_dir(dir).unwrap() {
    let path = entry.unwrap().path();
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    if path.is_dir() {
      if !UNGUARDED_DIRS.contains(&name.as_str()) {
        walk(&path, found);
      }
    } else {
      found.push(path);
    }
  }
}

/// Whether `path` is the README or one of its translations at the root, `README.md` or `README.<lang>.md`:
/// the Korean one is Korean, and each names it in its language line.
fn is_readme(path: &Path) -> bool {
  let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
  path.parent() == Some(Path::new(ROOT)) && name.starts_with("README") && name.ends_with(".md")
}

/// The console bundle's Korean words.
fn is_korean_pack(path: &Path) -> bool {
  path == Path::new(ROOT).join("client/i18n/ko.json")
}

fn is_hangul(c: char) -> bool {
  HANGUL.iter().any(|&(low, high)| (low..=high).contains(&(c as u32)))
}

#[test]
fn no_hangul_in_any_file_of_the_checkout_but_the_readmes_and_the_korean_words() {
  let mut files = Vec::new();
  walk(Path::new(ROOT), &mut files);
  let mut found = Vec::new();
  for path in files.into_iter().filter(|path| !is_readme(path) && !is_korean_pack(path)) {
    let Ok(text) = fs::read_to_string(&path) else { continue };
    for (number, line) in text.lines().enumerate() {
      if line.chars().any(is_hangul) {
        found.push(format!("{}:{}", path.strip_prefix(ROOT).unwrap().display(), number + 1));
      }
    }
  }
  assert_eq!(found, Vec::<String>::new());
}
