//! The configuration file on disk.

use crate::{EditError, managed, set_block_settings};
use std::{
    borrow::Cow,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use stilra_os_api::{AtomicWrite, xdg};

/// Installs the embedded configuration only if no directory entry exists at `path`.
pub fn create_default(path: &Path, text: &str) -> io::Result<()> {
    if is_managed(path) {
        return Ok(());
    }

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
    if is_managed(path) {
        return Ok(());
    }

    let path = fs::canonicalize(path)?;
    let read = || read_regular(&path);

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

    let target = if is_managed(path) {
        Cow::Borrowed(path)
    } else {
        read_path(path)
    };
    ensure_block(&target, name, text)?;

    read_to_string(path)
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
/// ```text
/// if let Some(path) = stilra_config::default_path() {
///     assert!(path.ends_with("stilra/config"));
/// }
/// ```
pub fn default_path() -> Option<PathBuf> {
    let user = user_path();

    if let Some(path) = user.as_deref().and_then(managed_path) {
        return Some(path);
    }

    let Some(system) = std::env::var_os("STILRA_DEFAULT_CONFIG") else {
        return user;
    };

    if let Some(path) = &user
        && entry_exists(path)
    {
        return user;
    }

    let system = PathBuf::from(system);

    if system.is_file() {
        return Some(system);
    }

    user
}

/// The text of the file at [`default_path`], or `None` when there is none or it cannot be read.
pub fn default_source() -> Option<String> {
    default_path().and_then(|path| read_to_string(&path).ok())
}

fn user_path() -> Option<PathBuf> {
    xdg::config_home().map(|dir| dir.join("stilra").join(managed::LEGACY))
}

fn managed_path(user: &Path) -> Option<PathBuf> {
    let path = user.with_file_name(managed::SOURCE);
    entry_exists(&path).then_some(path)
}

/// Reads a user's config or the system default, sharing a byte limit across all inputs.
/// The caller supplies the account's config home and retains its current file access.
///
/// ```no_run
/// # use std::path::Path;
/// let home = Path::new("/home/alice/.config");
/// let source = stilra_config::read_user_config(Some(home), 1024 * 1024)?;
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn read_user_config(config_home: Option<&Path>, limit: u64) -> io::Result<String> {
    let mut remaining = limit;
    let mut read = |path: &Path| {
        // Open first and check the descriptor: a path swapped for a pipe must not block.
        let file = stilra_sys::fs::open_regular_follow_links(path).map_err(|error| {
            if error.kind() == io::ErrorKind::InvalidInput {
                io::Error::from(io::ErrorKind::InvalidData)
            } else {
                error
            }
        })?;

        if file.metadata()?.len() > remaining {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }

        if remaining == 0 {
            return Ok(String::new());
        }

        let mut bytes = Vec::new();
        let result = file
            .take(remaining.saturating_add(1))
            .read_to_end(&mut bytes);
        let consumed = bytes.len() as u64;
        let exceeded = consumed > remaining;
        remaining = remaining.saturating_sub(consumed);
        result?;

        if exceeded {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }

        String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    };

    let user = config_home.map(|directory| {
        let path = directory.join("stilra").join(managed::LEGACY);

        match managed_path(&path) {
            Some(path) => managed::read(&path, &mut read),
            None => read(&path),
        }
    });

    match user {
        Some(Ok(source)) => Ok(source),
        _ => match std::env::var_os("STILRA_DEFAULT_CONFIG") {
            Some(system) => read(Path::new(&system)),
            None => user.unwrap_or_else(|| Err(io::ErrorKind::NotFound.into())),
        },
    }
}

fn entry_exists(path: &Path) -> bool {
    !matches!(path.symlink_metadata(), Err(error) if error.kind() == io::ErrorKind::NotFound)
}

pub(super) fn is_managed(path: &Path) -> bool {
    user_path().is_some_and(|user| user.with_file_name(managed::SOURCE) == path)
}

fn read_path(path: &Path) -> Cow<'_, Path> {
    let target = edit_path(path);

    if !entry_exists(&target) {
        return Cow::Borrowed(path);
    }

    target
}

fn read_regular(path: &Path) -> io::Result<String> {
    let mut text = String::new();
    stilra_sys::fs::open_regular_follow_links(path)?.read_to_string(&mut text)?;
    Ok(text)
}

/// Reads the shared config, applying Home Manager overrides where configured.
/// See [`default_path`] for source selection.
pub fn read_to_string(path: &Path) -> io::Result<String> {
    if is_managed(path) {
        return managed::read(path, read_regular);
    }

    read_regular(&read_path(path))
}

/// Reads the compositor snapshot while preserving UTF-8 diagnostics for ordinary files.
pub fn read_bytes(path: &Path) -> io::Result<Vec<u8>> {
    if is_managed(path) {
        return read_to_string(path).map(String::into_bytes);
    }

    let mut bytes = Vec::new();
    stilra_sys::fs::open_regular_follow_links(&read_path(path))?.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Returns the write path for a config, redirecting the installed system default
/// to the user's config.
///
/// ```text
/// use std::path::Path;
/// let path = stilra_config::edit_path(Path::new("/tmp/custom.conf"));
/// assert!(path.is_absolute());
/// ```
pub fn edit_path(path: &Path) -> Cow<'_, Path> {
    if is_managed(path) {
        return Cow::Owned(path.with_file_name(managed::LOCAL));
    }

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
    edit(path, |source| set_block_settings(source, block, settings))
}

/// Set one key on several outputs under a single directory lock and atomic write.
/// An empty output name selects the shared output block.
pub fn edit_outputs(path: &Path, key: &str, values: &[(&str, &str)]) -> Result<bool, EditError> {
    edit(path, |source| {
        values
            .iter()
            .try_fold(source.to_owned(), |text, (output, value)| {
                crate::edit::set_output(&text, output, key, value)
            })
    })
}

fn edit(
    path: &Path,
    update: impl FnOnce(&str) -> Result<String, EditError>,
) -> Result<bool, EditError> {
    let target = edit_path(path);
    let managed = is_managed(path);
    let system = (!managed && target.as_ref() != path).then_some(path);
    let path = target.as_ref();

    if managed && path.is_symlink() {
        return Err(io::Error::other("managed overrides must be a regular file").into());
    }

    let path = match fs::canonicalize(path) {
        Ok(resolved) => resolved,
        Err(error) if error.kind() == io::ErrorKind::NotFound && !path.is_symlink() => path.into(),
        Err(error) => return Err(error.into()),
    };

    if let Some(parent) = path.parent().filter(|path| !path.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }

    let _lock = lock_directory(&path)?;

    let source = match read_regular(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            system.map(read_regular).transpose()?.unwrap_or_default()
        }
        Err(error) => return Err(error.into()),
    };

    let updated = update(&source)?;

    if updated == source {
        return Ok(false);
    }

    AtomicWrite::new(&path)
        .mode(0o600)
        .write(updated.as_bytes())?;

    Ok(true)
}
