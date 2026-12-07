//! Preferences edited by the user, shared by windows in one Files process.

use std::{cell::Cell, fs, path::Path};

use super::super::theme::Settings;

const KEYS: [&str; 5] = ["view", "sort", "hidden", "list-size", "grid-size"];

pub(in crate::app) struct Preferences {
    legacy_zoom: [Option<usize>; 2],
    edits: Cell<[Option<&'static str>; KEYS.len()]>,
    details_widths: Cell<Option<[i32; 4]>>,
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
            details_widths: Cell::default(),
        }
    }

    pub(in crate::app) fn apply(&self, settings: &mut Settings) {
        settings.grid.apply_zoom(self.legacy_zoom);

        for (key, value) in self.changed() {
            let applied = settings.apply(key, value);
            debug_assert!(applied);
        }

        if let Some(widths) = self.details_widths.get() {
            settings.details_widths = Some(widths);
        }
    }

    pub(super) fn remember_details_widths(&self, widths: [i32; 4]) {
        self.details_widths.set(Some(widths));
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
        let widths = self.widths_value();
        let mut changes: Vec<(&str, &str)> = self.changed().collect();

        if let Some(value) = widths.as_deref() {
            changes.push(("details-widths", value));
        }

        if !changes.is_empty() {
            stilra_config::edit_file(path, "files", &changes)?;
        }

        Ok(())
    }

    pub(super) fn save_picker_widths(&self, path: &Path) -> Result<(), stilra_config::EditError> {
        if let Some(value) = self.widths_value() {
            stilra_config::edit_file(path, "files", &[("details-widths", value)])?;
        }

        Ok(())
    }

    fn widths_value(&self) -> Option<String> {
        let [name, size, modified, kind] = self.details_widths.get()?;

        Some(format!("{name} {size} {modified} {kind}"))
    }
}
