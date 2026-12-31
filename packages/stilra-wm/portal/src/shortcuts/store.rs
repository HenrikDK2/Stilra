//! `$XDG_STATE_HOME/stilra/share-shortcuts`: triggers bound per app.
//!
//! First line `wm-share-shortcuts 1`; any other header ignores the whole file
//! and it is never overwritten. Then one entry per line:
//! `<app id>\t<shortcut id>\t<trigger>`, fields escaped like the grants file.
//! A bound shortcut is remembered when the user keeps Remember on; the next
//! BindShortcuts of the same app and id restores that trigger instead of the
//! app's preference. Writes replace the file atomically.
use super::trigger::MAX_FIELD;
use crate::permissions::grants::{Escaped, fields, state_file, write_atomic};

use std::{fmt::Write, fs, io, path::PathBuf};
use stilra_log::StallGuard;

const HEADER: &str = "wm-share-shortcuts 1";

/// Bounds on what any bus peer can make the file hold.
const MAX_ENTRIES: usize = 1024;
/// Typical line length, to size the file text once.
const LINE_BYTES: usize = 64;

/// One remembered trigger.
#[derive(Debug, PartialEq, Eq)]
struct Entry {
    app_id: String,
    shortcut_id: String,
    trigger: String,
}

/// The remembered triggers and where they live.
pub struct Store {
    path: Option<PathBuf>,
    entries: Vec<Entry>,
    /// The file exists but is unusable: saves are refused.
    locked: bool,
}

impl Store {
    pub(super) fn in_memory() -> Self {
        Self::empty(None, false)
    }

    pub fn load() -> Self {
        let path = state_file("share-shortcuts");

        let Some(file) = &path else {
            return Self::empty(path, false);
        };

        let text = match fs::read_to_string(file) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Self::empty(path, false);
            }
            Err(error) => {
                stilra_log::warn!("app", "wm-portal: cannot read {}: {error}", file.display());
                return Self::empty(path, true);
            }
        };

        if text.is_empty() {
            return Self::empty(path, false);
        }

        let mut lines = text.strip_suffix('\n').unwrap_or(&text).split('\n');

        if lines.next() != Some(HEADER) {
            stilra_log::warn!("app", "wm-portal: {} has an unknown header", file.display());
            return Self::empty(path, true);
        }

        let entries = lines.filter_map(parse_line).collect();

        Self {
            path,
            entries,
            locked: false,
        }
    }

    fn empty(path: Option<PathBuf>, locked: bool) -> Self {
        Self {
            path,
            entries: Vec::new(),
            locked,
        }
    }

    pub fn entries(&self) -> impl Iterator<Item = (&str, &str, &str)> {
        self.entries.iter().map(|entry| {
            (
                entry.app_id.as_str(),
                entry.shortcut_id.as_str(),
                entry.trigger.as_str(),
            )
        })
    }

    /// The trigger remembered for this app's shortcut.
    pub fn trigger(&self, app_id: &str, shortcut_id: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|entry| entry.app_id == app_id && entry.shortcut_id == shortcut_id)
            .map(|entry| entry.trigger.as_str())
    }

    /// Remembers `trigger`; writes the file only when something changed.
    pub fn remember(&mut self, app_id: &str, shortcut_id: &str, trigger: &str) {
        let oversized = [app_id, shortcut_id, trigger]
            .iter()
            .any(|field| field.len() > MAX_FIELD);
        let known = self.trigger(app_id, shortcut_id);

        if app_id.is_empty()
            || oversized
            || (known.is_none() && self.entries.len() >= MAX_ENTRIES)
            || known == Some(trigger)
        {
            return;
        }

        self.entries
            .retain(|entry| !(entry.app_id == app_id && entry.shortcut_id == shortcut_id));
        self.entries.push(Entry {
            app_id: app_id.into(),
            shortcut_id: shortcut_id.into(),
            trigger: trigger.into(),
        });

        self.save();
    }

    /// Forgets the trigger of this app's shortcut; writes only when it existed.
    pub fn forget(&mut self, app_id: &str, shortcut_id: &str) {
        let before = self.entries.len();

        self.entries
            .retain(|entry| !(entry.app_id == app_id && entry.shortcut_id == shortcut_id));

        if self.entries.len() != before {
            self.save();
        }
    }

    fn save(&self) {
        let Some(path) = self.path.as_ref().filter(|_| !self.locked) else {
            return;
        };

        let _stall = StallGuard::start("portal", "shortcuts save", 16);

        if let Err(error) = write_atomic(path, &self.encode()) {
            stilra_log::warn!("app", "wm-portal: cannot save {}: {error}", path.display());
        }
    }

    /// The file text of every entry.
    pub(crate) fn encode(&self) -> String {
        let mut text = String::with_capacity(self.entries.len() * LINE_BYTES + HEADER.len() + 1);
        text.push_str(HEADER);
        text.push('\n');

        for entry in &self.entries {
            let start = text.len();
            let mut field = Escaped(&mut text);
            let written = field
                .write_str(&entry.app_id)
                .and_then(|()| field.separate())
                .and_then(|()| field.write_str(&entry.shortcut_id))
                .and_then(|()| field.separate())
                .and_then(|()| field.write_str(&entry.trigger));

            match written {
                Ok(()) => text.push('\n'),
                Err(error) => {
                    stilra_log::warn!("app", "wm-portal: shortcut not written: {error}");
                    text.truncate(start);
                }
            }
        }

        text
    }
}

/// Number of well-formed entries after the header.
pub(super) fn decode_lines(text: &str) -> usize {
    text.lines().skip(1).filter_map(parse_line).count()
}

fn parse_line(line: &str) -> Option<Entry> {
    let [app_id, shortcut_id, trigger] = fields::<3>(line)?;

    if app_id.is_empty()
        || shortcut_id.is_empty()
        || trigger.is_empty()
        || trigger.len() > MAX_FIELD
    {
        return None;
    }

    Some(Entry {
        app_id: app_id.into_owned(),
        shortcut_id: shortcut_id.into_owned(),
        trigger: trigger.into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::{MAX_ENTRIES, MAX_FIELD, Store};

    #[test]
    fn remembered_triggers_are_bounded() {
        let mut store = Store::empty(None, false);

        store.remember("app", &"x".repeat(MAX_FIELD + 1), "Ctrl+J");
        assert_eq!(store.entries().count(), 0);

        for index in 0..MAX_ENTRIES + 5 {
            store.remember("app", &index.to_string(), "Ctrl+J");
        }

        assert_eq!(store.entries().count(), MAX_ENTRIES);

        store.remember("app", "0", "Ctrl+K");
        assert_eq!(store.trigger("app", "0"), Some("Ctrl+K"));
    }
}
