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
    fmt::Write,
    fs, io,
    path::{Path, PathBuf},
};

use wm_portal_core::state_file::{Escaped, fields, state_file, write_atomic};

const HEADER: &str = "wm-share-grants 1";
const FIELDS: usize = 5;
/// Typical line length, to size the file text once.
const LINE_BYTES: usize = 96;

/// Default location; `None` when neither XDG_STATE_HOME nor HOME is set.
pub fn default_path() -> Option<PathBuf> {
    state_file("share-grants")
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    /// Bytes as the pre-split encoder wrote them: users' files must keep loading.
    const OLD: &str = "wm-share-grants 1\n\
        0123456789abcdef0123456789abcdef\tapp\\twith\\\\slash\\r\\n\toutput:DP-1\t\t7\n\
        fedcba9876543210fedcba9876543210\torg.example.App\t\
        region:DP-1:1,2,30,40:pin=term\tcursor=embedded,fps=60,switch=yes\t1700000000\n";

    #[test]
    fn a_file_written_by_the_old_format_loads_and_reencodes_unchanged() {
        let path = std::env::temp_dir().join(format!("old-grants-{}", std::process::id()));
        fs::write(&path, OLD).unwrap();
        let grants = load(&path);
        fs::remove_file(path).unwrap();
        let grants = grants.unwrap();

        assert_eq!(grants.len(), 2);
        assert_eq!(grants[0].1.app_key, "app\twith\\slash\r\n");
        assert_eq!(grants[1].1.selection.options.fps, Some(60));
        assert!(grants[1].1.selection.options.switchable);
        assert_eq!(grants[1].1.last_used, 1_700_000_000);
        assert_eq!(encode(grants.iter().map(|(id, grant)| (id, grant))), OLD);
    }
}
