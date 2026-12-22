//! Replacing a file whole, so a reader never sees it half-written.

use std::fs::{self, Permissions};
use std::io::{self, Write};
use std::path::Path;

/// Replace the file at `path` with `contents`, through a temporary file beside it. The new file takes
/// `permissions` where given, else the owner's read and write alone.
pub fn replace_file(path: &Path, contents: &[u8], permissions: Option<Permissions>) -> io::Result<()> {
  let dir = match path.parent() {
    Some(dir) if !dir.as_os_str().is_empty() => dir,
    _ => Path::new("."),
  };
  let mut temporary = tempfile::NamedTempFile::new_in(dir)?;
  temporary.write_all(contents)?;
  if let Some(permissions) = permissions {
    fs::set_permissions(temporary.path(), permissions)?;
  }
  temporary.persist(path).map_err(|failed| failed.error)?;
  Ok(())
}
