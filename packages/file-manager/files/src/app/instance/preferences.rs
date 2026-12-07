//! Preferences edited by the user, shared by windows in one Files process.

use std::{cell::Cell, fs, path::Path};

use super::super::theme::Settings;

const KEYS: [&str; 5] = ["view", "sort", "hidden", "list-size", "grid-size"];

pub(in crate::app) struct Preferences {
    legacy_zoom: [Option<usize>; 2],
    edits: Cell<[Option<&'static str>; KEYS.len()]>,
}

impl Preferences {
    pub(super) fn load() -> Self {
        let legacy_zoom = ["files-list-zoom", "files-grid-zoom"].map(|name| {
            let path = stilra_os::xdg::state_home()?.join("stilra").join(name);
            fs::read_to_string(path).ok()?.trim().parse().ok()
        });

        Self {
            legacy_zoom,
            edits: Cell::default(),
        }
    }

    pub(in crate::app) fn apply(&self, settings: &mut Settings) {
        settings.grid.apply_zoom(self.legacy_zoom);

        for (key, value) in self.changed() {
            let applied = settings.apply(key, value);
            debug_assert!(applied);
        }
    }

    pub(super) fn remember(&self, key: &str, value: &'static str) {
        let mut edits = self.edits.get();
        let index = KEYS
            .iter()
            .position(|&name| name == key)
            .expect("preference key");
        edits[index] = Some(value);
        self.edits.set(edits);
    }

    fn changed(&self) -> impl Iterator<Item = (&'static str, &'static str)> {
        KEYS.into_iter()
            .zip(self.edits.get())
            .filter_map(|(key, value)| Some((key, value?)))
    }

    pub(super) fn save(&self, path: &Path) -> Result<(), stilra_config::EditError> {
        let changes = self.changed().collect::<Vec<_>>();

        if !changes.is_empty() {
            stilra_config::edit_file(path, "files", &changes)?;
        }

        Ok(())
    }
}
