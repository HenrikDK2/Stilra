//! The configuration file on disk.

use crate::{EditError, set_block_settings};
use std::{
    borrow::Cow,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use stilra_os::{AtomicWrite, xdg};

/// Installs the embedded configuration only if no directory entry exists at `path`.
pub fn create_default(path: &Path, text: &str) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }

    match AtomicWrite::new(path).mode(0o600).publish(
        |file| file.write_all(text.as_bytes()),
        stilra_sys::rename::exclusive,
    ) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        result => result,
    }
}

/// Appends a missing top-level block to a writable configuration.
///
/// ```no_run
/// # use std::path::Path;
/// stilra_config::ensure_block(Path::new("config"), "panel", "panel { }\n").unwrap();
/// ```
pub fn ensure_block(path: &Path, name: &str, text: &str) -> io::Result<()> {
    let path = fs::canonicalize(path)?;
    let read = || fs::read_to_string(&path);

    if path.metadata()?.permissions().readonly() || has_block(&read()?, name) {
        return Ok(());
    }

    let _lock = lock_directory(&path)?;
    let mut source = read()?;

    if !has_block(&source, name) {
        if !source.is_empty() {
            if !source.ends_with('\n') {
                source.push('\n');
            }

            source.push('\n');
        }

        source.push_str(text);
        AtomicWrite::new(&path).write(source.as_bytes())?;
    }

    Ok(())
}

/// Installs a component's block and reads the shared config.
/// A standalone component may create the default path. An explicit path must exist.
pub fn load_block(explicit: Option<&Path>, name: &str, text: &str) -> io::Result<String> {
    let default;

    let path = if let Some(path) = explicit {
        path
    } else {
        let Some(path) = default_path() else {
            return Ok(text.to_owned());
        };

        default = path;
        create_default(&default, text)?;
        &default
    };

    ensure_block(path, name, text)?;

    fs::read_to_string(path)
}

fn has_block(source: &str, name: &str) -> bool {
    let mut depth = 0usize;

    for line in source.lines() {
        let line = crate::uncomment_color_value(line).trim();

        if let Some(header) = crate::block_header(line) {
            if depth == 0 && header.trim() == name {
                return true;
            }

            depth += usize::from(!line.ends_with('}'));
        } else if line == "}" {
            depth = depth.saturating_sub(1);
        }
    }

    false
}

fn lock_directory(path: &Path) -> io::Result<fs::File> {
    let parent = path.parent().filter(|path| !path.as_os_str().is_empty());
    let directory = fs::File::open(parent.unwrap_or(Path::new(".")))?;
    directory.lock()?;

    Ok(directory)
}

/// The user's XDG config file, or the system default when no user entry exists.
/// Returns `None` when neither path can be resolved.
///
/// ```
/// if let Some(path) = stilra_config::default_path() {
///     assert!(path.ends_with("stilra/config"));
/// }
/// ```
pub fn default_path() -> Option<PathBuf> {
    let user = user_path();
    let Some(system) = std::env::var_os("STILRA_DEFAULT_CONFIG") else {
        return user;
    };

    if let Some(path) = &user
        && !matches!(path.symlink_metadata(), Err(error) if error.kind() == io::ErrorKind::NotFound)
    {
        return user;
    }

    let system = PathBuf::from(system);

    if system.is_file() {
        return Some(system);
    }

    user
}

fn user_path() -> Option<PathBuf> {
    xdg::config_home().map(|dir| dir.join("stilra/config"))
}

/// Returns the write path for a config, redirecting the installed system default
/// to the user's config.
///
/// ```
/// use std::path::Path;
/// let path = stilra_config::edit_path(Path::new("/tmp/custom.conf"));
/// assert!(path.is_absolute());
/// ```
pub fn edit_path(path: &Path) -> Cow<'_, Path> {
    if std::env::var_os("STILRA_DEFAULT_CONFIG").as_deref() == Some(path.as_os_str())
        && let Some(user) = user_path()
    {
        return Cow::Owned(user);
    }

    Cow::Borrowed(path)
}

/// Sets `settings` in `block` of the file at `path` (see [`set_block_settings`]).
///
/// A missing file is created with mode 0600. A symlink is followed, so the link
/// stays a link. The file is rewritten atomically and only when the text changes.
/// Editing the installed system default creates or updates the user config.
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
    let target = edit_path(path);
    let system = (target.as_ref() != path).then_some(path);
    let path = target.as_ref();

    let path = match fs::canonicalize(path) {
        Ok(resolved) => resolved,
        Err(error) if error.kind() == io::ErrorKind::NotFound && !path.is_symlink() => path.into(),
        Err(error) => return Err(error.into()),
    };

    if let Some(parent) = path.parent().filter(|path| !path.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }

    let _lock = lock_directory(&path)?;

    let source = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => system
            .map(fs::read_to_string)
            .transpose()?
            .unwrap_or_default(),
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
