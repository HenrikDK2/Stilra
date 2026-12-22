//! `$XDG_STATE_HOME/stilra/share-grants`: persistent (mode 2) grants.
//!
//! First line `wm-share-grants 1`; any other header ignores the whole file.
//! An unusable file (unreadable, not UTF-8, unknown header) is never
//! overwritten: saves are refused until it is fixed or removed.
//! Then one grant per line: `<id>\t<app key>\t<source>\t<options>\t<last used>`.
//! Tab, newline and backslash inside fields escape as `\t`, `\n`, `\\`.
//! Malformed lines are skipped. Writes replace the file atomically, mode 0600.
use super::{Grant, Persist, valid_id};
use crate::permissions::grants::source::{Options, Selection, Source};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

use stilra_os::{AtomicWrite, xdg};

const HEADER: &str = "wm-share-grants 1";
const FIELDS: usize = 5;

/// Default location; `None` when neither XDG_STATE_HOME nor HOME is set.
pub fn default_path() -> Option<PathBuf> {
    state_file("share-grants")
}

/// `$XDG_STATE_HOME/stilra/<name>`; `None` when neither XDG_STATE_HOME nor
/// HOME is set.
pub(crate) fn state_file(name: &str) -> Option<PathBuf> {
    let state = xdg::state_home().or_else(|| {
        // Keep the relative path used by the portal when HOME is explicitly empty.
        std::env::var_os("HOME")
            .filter(|home| home.is_empty())
            .map(|_| PathBuf::from(".local/state"))
    })?;

    Some(state.join("stilra").join(name))
}

/// Reads every well-formed grant. A missing or empty file is an empty store;
/// `None` (logged) when the file exists but is unusable.
pub fn load(path: &Path) -> Option<Vec<(String, Grant)>> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Some(Vec::new()),
        Err(error) => {
            stilra_log::warn!("app", "wm-portal: cannot read {}: {error}", path.display());
            return None;
        }
    };

    if text.is_empty() {
        return Some(Vec::new());
    }

    let mut lines = text.strip_suffix('\n').unwrap_or(&text).split('\n');

    if lines.next() != Some(HEADER) {
        stilra_log::warn!("app", "wm-portal: {} has an unknown header", path.display());
        return None;
    }

    Some(lines.filter_map(parse_line).collect())
}

fn parse_line(line: &str) -> Option<(String, Grant)> {
    let fields: Vec<String> = line.split('\t').map(unescape).collect::<Option<_>>()?;

    let [id, app_key, source, options, last_used] = <[String; FIELDS]>::try_from(fields).ok()?;

    if !valid_id(&id) || app_key.is_empty() {
        return None;
    }

    let grant = Grant {
        app_key,
        selection: Selection {
            source: Source::parse(&source)?,
            options: Options::parse(&options)?,
        },
        persist: Persist::Permanent,
        last_used: last_used.parse().ok()?,
    };

    Some((id, grant))
}

/// Writes all permanent grants through a temporary file and rename.
pub fn save<'grant>(
    path: &Path,
    grants: impl Iterator<Item = (&'grant String, &'grant Grant)>,
) -> io::Result<()> {
    let mut text = format!("{HEADER}\n");

    for (id, grant) in grants.filter(|(_, grant)| grant.persist == Persist::Permanent) {
        let fields = [
            id.clone(),
            grant.app_key.clone(),
            grant.selection.source.to_string(),
            grant.selection.options.to_string(),
            grant.last_used.to_string(),
        ];

        let escaped: Vec<String> = fields.iter().map(|field| escape(field)).collect();

        text.push_str(&escaped.join("\t"));
        text.push('\n');
    }

    write_atomic(path, &text)
}

/// Replaces `path` with `text` through a temporary file and rename, mode 0600.
pub(crate) fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    // No fsync: this runs on the portal's single epoll loop, and a stall there
    // stutters live PipeWire streams. The rename still replaces atomically.
    AtomicWrite::private(path)
        .without_sync()
        .write(text.as_bytes())
}

pub(crate) fn escape(field: &str) -> String {
    let mut escaped = String::with_capacity(field.len());

    for character in field.chars() {
        match character {
            '\t' => escaped.push_str("\\t"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\\' => escaped.push_str("\\\\"),
            other => escaped.push(other),
        }
    }

    escaped
}

/// `None` for an unknown escape or a trailing backslash (malformed line).
pub(crate) fn unescape(field: &str) -> Option<String> {
    let mut text = String::with_capacity(field.len());
    let mut characters = field.chars();

    while let Some(character) = characters.next() {
        if character != '\\' {
            text.push(character);
            continue;
        }

        match characters.next()? {
            't' => text.push('\t'),
            'n' => text.push('\n'),
            'r' => text.push('\r'),
            '\\' => text.push('\\'),
            _ => return None,
        }
    }

    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_and_unescape_preserve_carriage_returns_and_newlines() {
        let raw = "app\rwith\r\ncr\tand\\slash\r";
        let escaped = escape(raw);
        assert!(!escaped.contains(['\r', '\n', '\t']));
        assert_eq!(unescape(&escaped).as_deref(), Some(raw));
        assert!(unescape("bad\\x").is_none());
        assert!(unescape("trailing\\").is_none());
    }
}
