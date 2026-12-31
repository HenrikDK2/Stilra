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
    borrow::Cow,
    fmt::{self, Write},
    fs, io,
    path::{Path, PathBuf},
};

use stilra_os::{AtomicWrite, xdg};

const HEADER: &str = "wm-share-grants 1";
const FIELDS: usize = 5;
/// Typical line length, to size the file text once.
const LINE_BYTES: usize = 96;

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
    let [id, app_key, source, options, last_used] = fields::<FIELDS>(line)?;

    if !valid_id(&id) || app_key.is_empty() {
        return None;
    }

    let grant = Grant {
        app_key: app_key.into_owned(),
        selection: Selection {
            source: Source::parse(&source)?,
            options: Options::parse(&options)?,
        },
        persist: Persist::Permanent,
        last_used: last_used.parse().ok()?,
    };

    Some((id.into_owned(), grant))
}

/// The grants of every well-formed line after the header.
pub(crate) fn decode_lines(text: &str) -> impl Iterator<Item = (String, Grant)> + '_ {
    text.lines().skip(1).filter_map(parse_line)
}

/// Writes all permanent grants through a temporary file and rename.
pub fn save<'grant>(
    path: &Path,
    grants: impl Iterator<Item = (&'grant String, &'grant Grant)>,
) -> io::Result<()> {
    write_atomic(path, &encode(grants))
}

/// The grants file text of the permanent grants among `grants`.
pub(crate) fn encode<'grant>(
    grants: impl Iterator<Item = (&'grant String, &'grant Grant)>,
) -> String {
    let mut text = String::with_capacity(grants.size_hint().0 * LINE_BYTES + HEADER.len() + 1);
    text.push_str(HEADER);
    text.push('\n');

    for (id, grant) in grants.filter(|(_, grant)| grant.persist == Persist::Permanent) {
        let start = text.len();
        let selection = &grant.selection;
        let mut field = Escaped(&mut text);
        // Writing into a `String` only fails when a `Display` impl reports it.
        let written = field
            .write_str(id)
            .and_then(|()| field.separate())
            .and_then(|()| field.write_str(&grant.app_key))
            .and_then(|()| field.separate())
            .and_then(|()| write!(field, "{}", selection.source))
            .and_then(|()| field.separate())
            .and_then(|()| write!(field, "{}", selection.options))
            .and_then(|()| field.separate())
            .and_then(|()| write!(field, "{}", grant.last_used));

        match written {
            Ok(()) => text.push('\n'),
            Err(error) => {
                stilra_log::warn!("app", "wm-portal: grant {id} not written: {error}");
                text.truncate(start);
            }
        }
    }

    text
}

/// Appends written text to a line with the file's escapes.
pub(crate) struct Escaped<'text>(pub(crate) &'text mut String);

impl Escaped<'_> {
    /// The unescaped tab between two fields.
    pub(crate) fn separate(&mut self) -> fmt::Result {
        self.0.push('\t');

        Ok(())
    }
}

impl Write for Escaped<'_> {
    fn write_str(&mut self, field: &str) -> fmt::Result {
        let mut plain = 0;

        for (index, byte) in field.bytes().enumerate() {
            let escape = match byte {
                b'\t' => "\\t",
                b'\n' => "\\n",
                b'\r' => "\\r",
                b'\\' => "\\\\",
                _ => continue,
            };

            self.0.push_str(&field[plain..index]);
            self.0.push_str(escape);
            plain = index + 1;
        }

        self.0.push_str(&field[plain..]);

        Ok(())
    }
}

/// Exactly `N` tab-separated fields of `line`, unescaped.
pub(crate) fn fields<const N: usize>(line: &str) -> Option<[Cow<'_, str>; N]> {
    let mut split = line.split('\t');
    let mut fields = [const { Cow::Borrowed("") }; N];

    for field in &mut fields {
        *field = unescape(split.next()?)?;
    }

    split.next().is_none().then_some(fields)
}

/// Replaces `path` with `text` through a temporary file and rename, mode 0600.
pub(crate) fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    // No fsync: this runs on the portal's single epoll loop, and a stall there
    // stutters live PipeWire streams. The rename still replaces atomically.
    AtomicWrite::private(path)
        .without_sync()
        .write(text.as_bytes())
}

/// `None` for an unknown escape or a trailing backslash (malformed line).
pub(crate) fn unescape(field: &str) -> Option<Cow<'_, str>> {
    if !field.contains('\\') {
        return Some(Cow::Borrowed(field));
    }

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

    Some(Cow::Owned(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_and_unescape_preserve_carriage_returns_and_newlines() {
        let raw = "app\rwith\r\ncr\tand\\slash\r";
        let mut escaped = String::new();
        Escaped(&mut escaped).write_str(raw).unwrap();
        assert!(!escaped.contains(['\r', '\n', '\t']));
        assert_eq!(unescape(&escaped).as_deref(), Some(raw));
        assert!(unescape("bad\\x").is_none());
        assert!(unescape("trailing\\").is_none());
    }
}
