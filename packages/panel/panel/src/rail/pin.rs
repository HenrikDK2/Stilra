//! Saves app pins in the shared configuration.

use std::{io, path::Path};

use crate::{Content, State, config};
use stilra_desktop::AppGroup;

pub(crate) enum Edit {
    Insert { key: String, before: Option<String> },
    Remove(String),
}

impl State {
    pub(crate) fn edit_pin(
        &mut self,
        content: &mut Content,
        path: Option<&Path>,
        output: u32,
        edit: Edit,
    ) {
        let Some(path) = path else {
            return;
        };

        let apps = self
            .screens
            .get_mut(output)
            .and_then(|screen| screen.rail.as_ref());
        let current = config::load(Some(path));
        let Some(mut ids) = current
            .dock
            .or_else(|| apps.map(|rail| bookmarks(&rail.plan.apps)))
        else {
            return;
        };

        let key = match &edit {
            Edit::Insert { key, .. } | Edit::Remove(key) => key,
        };

        ids.retain(|id| id != key && content.dock.app_key(id) != *key);

        if let Edit::Insert { key, before } = edit {
            let slot = before
                .and_then(|anchor| ids.iter().position(|id| content.dock.app_key(id) == anchor))
                .unwrap_or(ids.len());
            ids.insert(slot, key);
        }

        match set_dock(path, &ids) {
            Ok(()) => {
                content.dock.reload();
                self.apply_config(content, config::load(Some(path)));
                self.desktop.changed = true;
            }
            Err(error) => stilra_log::warn!("app", "dock pin: {}: {error}", path.display()),
        }
    }
}

fn bookmarks(apps: &[AppGroup]) -> Vec<String> {
    apps.iter()
        .filter(|app| app.bookmarked)
        .map(|app| app.key.clone())
        .collect()
}

fn set_dock(path: &Path, ids: &[String]) -> io::Result<()> {
    let value = if ids.is_empty() {
        "\"\"".to_owned()
    } else {
        ids.join(" ")
    };

    stilra_config::edit_file(path, "panel", &[("dock", value)])
        .map(|_| ())
        .map_err(io::Error::other)
}
