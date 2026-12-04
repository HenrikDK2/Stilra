//! XDG base directories.
//!
//! An unset or empty variable counts as unset. User directories fall back
//! to their `$HOME` default; [`runtime_dir`] has none.
//!
//! ```no_run
//! let config = shared_os::xdg::config_home().map(|dir| dir.join("wm/config"));
//! ```

use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
};

/// Search path used when `XDG_DATA_DIRS` is unset or empty.
const DEFAULT_DATA_DIRS: &str = "/usr/local/share:/usr/share";

/// Value of environment variable `name`, unless unset or empty.
fn non_empty(name: &str) -> Option<OsString> {
    env::var_os(name).filter(|value| !value.is_empty())
}

/// Directory from `variable`, else `default` below `$HOME`.
fn user_dir(variable: &str, default: impl AsRef<Path>) -> Option<PathBuf> {
    non_empty(variable)
        .map(PathBuf::from)
        .or_else(|| home().map(|home| home.join(default)))
}

/// `$HOME`.
pub fn home() -> Option<PathBuf> {
    non_empty("HOME").map(PathBuf::from)
}

/// `$XDG_CONFIG_HOME`, default `~/.config`.
pub fn config_home() -> Option<PathBuf> {
    user_dir("XDG_CONFIG_HOME", ".config")
}

/// `$XDG_STATE_HOME`, default `~/.local/state`.
pub fn state_home() -> Option<PathBuf> {
    user_dir("XDG_STATE_HOME", ".local/state")
}

/// `$XDG_CACHE_HOME`, default `~/.cache`.
pub fn cache_home() -> Option<PathBuf> {
    user_dir("XDG_CACHE_HOME", ".cache")
}

/// `$XDG_DATA_HOME`, default `~/.local/share`.
pub fn data_home() -> Option<PathBuf> {
    user_dir("XDG_DATA_HOME", ".local/share")
}

/// `$XDG_DATA_DIRS` entries, default `/usr/local/share:/usr/share`.
pub fn data_dirs() -> Vec<PathBuf> {
    let dirs = non_empty("XDG_DATA_DIRS").unwrap_or_else(|| DEFAULT_DATA_DIRS.into());

    env::split_paths(&dirs).collect()
}

/// `$XDG_RUNTIME_DIR`; no default exists.
pub fn runtime_dir() -> Option<PathBuf> {
    non_empty("XDG_RUNTIME_DIR").map(PathBuf::from)
}
