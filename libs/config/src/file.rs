//! The configuration file on disk.

use crate::{EditError, set_block_settings};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

use stilra_os::{AtomicWrite, xdg};

/// The user's config file: `stilra/config` in the XDG config directory.
/// `None` when neither `XDG_CONFIG_HOME` nor `HOME` is usable.
///
/// ```
/// if let Some(path) = stilra_config::default_path() {
///     assert!(path.ends_with("stilra/config"));
/// }
/// ```
pub fn default_path() -> Option<PathBuf> {
    xdg::config_home().map(|dir| dir.join("stilra/config"))
}

/// Sets `settings` in `block` of the file at `path` (see [`set_block_settings`]).
///
/// A missing file is created with mode 0600. A symlink is followed, so the link
/// stays a link. The file is rewritten atomically and only when the text changes.
/// Returns whether it changed.
///
/// ```no_run
/// use stilra_config::{default_path, edit_file};
///
/// let path = default_path().unwrap();
/// edit_file(&path, "output", &[("peak", "1000")]).unwrap();
/// ```
pub fn edit_file<V: AsRef<str>>(
    path: &Path,
    block: &str,
    settings: &[(&str, V)],
) -> Result<bool, EditError> {
    let path = match fs::canonicalize(path) {
        Ok(resolved) => resolved,
        Err(error) if error.kind() == io::ErrorKind::NotFound && !path.is_symlink() => path.into(),
        Err(error) => return Err(error.into()),
    };

    let source = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error.into()),
    };

    let updated = set_block_settings(&source, block, settings)?;

    if updated == source {
        return Ok(false);
    }

    AtomicWrite::new(&path)
        .mode(0o600)
        .write(updated.as_bytes())?;

    Ok(true)
}
