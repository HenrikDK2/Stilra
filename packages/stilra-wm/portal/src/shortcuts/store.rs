//! `$XDG_STATE_HOME/stilra/share-shortcuts`: triggers bound per app.
//!
//! First line `wm-share-shortcuts 1`; any other header ignores the whole file
//! and it is never overwritten. Then one entry per line:
//! `<app id>\t<shortcut id>\t<trigger>`, fields escaped like the grants file.
//! A bound shortcut is remembered when the user keeps Remember on; the next
//! BindShortcuts of the same app and id restores that trigger instead of the
//! app's preference. Writes replace the file atomically.
use super::trigger::MAX_FIELD;
use crate::permissions::grants::{escape, state_file, unescape, write_atomic};

use std::{fs, io, path::PathBuf};

const HEADER: &str = "wm-share-shortcuts 1";

/// Bounds on what any bus peer can make the file hold.
const MAX_ENTRIES: usize = 1024;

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
    #[cfg(test)]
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
        let new = self.trigger(app_id, shortcut_id).is_none();

        if app_id.is_empty()
            || oversized
            || (new && self.entries.len() >= MAX_ENTRIES)
            || self.trigger(app_id, shortcut_id) == Some(trigger)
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

        let mut text = format!("{HEADER}\n");

        for entry in &self.entries {
            let fields = [&entry.app_id, &entry.shortcut_id, &entry.trigger];
            let escaped: Vec<String> = fields.iter().map(|field| escape(field)).collect();

            text.push_str(&escaped.join("\t"));
            text.push('\n');
        }

        if let Err(error) = write_atomic(path, &text) {
            stilra_log::warn!("app", "wm-portal: cannot save {}: {error}", path.display());
        }
    }
}

fn parse_line(line: &str) -> Option<Entry> {
    let fields: Vec<String> = line.split('\t').map(unescape).collect::<Option<_>>()?;
    let [app_id, shortcut_id, trigger] = <[String; 3]>::try_from(fields).ok()?;

    if app_id.is_empty()
        || shortcut_id.is_empty()
        || trigger.is_empty()
        || trigger.len() > MAX_FIELD
    {
        return None;
    }

    Some(Entry {
        app_id,
        shortcut_id,
        trigger,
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
