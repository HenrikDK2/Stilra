//! XDG directories and path field expansion.
//!
//! An unset or empty variable counts as unset. User directories fall back
//! to their `$HOME` default; [`runtime_dir`] has none.
//!
//! ```no_run
//! let config = stilra_os_api::xdg::config_home().map(|dir| dir.join("stilra/config"));
//! ```

use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
};

mod path;

pub use path::{expand_path, resolve_path};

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

/// `$XDG_PICTURES_DIR`, else the entry of `user-dirs.dirs`, else `~/Pictures`.
///
/// ```no_run
/// let shots = stilra_os_api::xdg::pictures_dir().map(|dir| dir.join("Screenshots"));
/// ```
pub fn pictures_dir() -> Option<PathBuf> {
    named_user_dir("XDG_PICTURES_DIR", "Pictures")
}

fn named_user_dir(variable: &str, default: &str) -> Option<PathBuf> {
    non_empty(variable)
        .map(PathBuf::from)
        .or_else(|| user_dirs_entry(variable))
        .or_else(|| home().map(|home| home.join(default)))
}

/// Directory named `variable` in `$XDG_CONFIG_HOME/user-dirs.dirs`: an
/// absolute path, or one below `$HOME`.
fn user_dirs_entry(variable: &str) -> Option<PathBuf> {
    let text = std::fs::read_to_string(config_home()?.join("user-dirs.dirs")).ok()?;
    let home = home()?;

    parse_user_dir(&text, &home, variable)
}

/// Reads the last valid absolute or home-relative assignment from an XDG user-dirs file.
///
/// ```text
/// use std::path::Path;
/// let source = r#"XDG_DOWNLOAD_DIR="$HOME/My Downloads""#;
/// let dir = stilra_os_api::xdg::parse_user_dir(source, Path::new("/home/sam"), "XDG_DOWNLOAD_DIR");
/// assert_eq!(dir.unwrap(), Path::new("/home/sam/My Downloads"));
/// ```
pub fn parse_user_dir(text: &str, home: &Path, variable: &str) -> Option<PathBuf> {
    text.lines().rev().find_map(|line| {
        let (key, value) = line.split_once('=')?;

        if key.trim() != variable {
            return None;
        }

        let value = user_dir_value(value.trim())?;

        if value == "$HOME" {
            return Some(home.to_owned());
        }

        if let Some(rest) = value.strip_prefix("$HOME/") {
            return Some(home.join(unescape_user_dir(rest.trim_start_matches('/'))));
        }

        value
            .starts_with('/')
            .then(|| PathBuf::from(unescape_user_dir(value)))
    })
}

/// A quoted assignment ends at the first unescaped quote. A comment
/// may follow it. Keep accepting plain paths from older configurations.
fn user_dir_value(value: &str) -> Option<&str> {
    let Some(quoted) = value.strip_prefix('"') else {
        return Some(value);
    };
    let mut chars = quoted.char_indices();

    while let Some((index, character)) = chars.next() {
        match character {
            '\\' => {
                chars.next()?;
            }
            '"' => {
                let tail = chars.as_str().trim_start();
                return (tail.is_empty() || tail.starts_with('#')).then_some(&quoted[..index]);
            }
            _ => {}
        }
    }

    None
}

fn unescape_user_dir(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();

    while let Some(character) = chars.next() {
        if character == '\\' && matches!(chars.peek(), Some('"' | '$' | '\\' | '`')) {
            result.push(chars.next().expect("peeked"));
        } else {
            result.push(character);
        }
    }

    result
}
