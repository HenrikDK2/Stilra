//! Saves app pins in the shared configuration.

use std::{io, path::Path};

use crate::Content;
use stilra_desktop::AppGroup;

/// Resolves visible anchors while retaining configured entries that are currently absent.
pub(crate) fn insert(
    content: &mut Content,
    apps: &[AppGroup],
    before: Option<&str>,
    key: String,
) -> Vec<String> {
    let mut ids = content.config.dock.clone().unwrap_or_else(|| {
        apps.iter()
            .filter(|app| app.bookmarked)
            .map(|app| app.key.clone())
            .collect()
    });

    ids.retain(|id| content.dock.app_key(id) != key);
    let slot = before
        .and_then(|anchor| ids.iter().position(|id| content.dock.app_key(id) == anchor))
        .unwrap_or(ids.len());
    ids.insert(slot, key);

    ids
}

/// Updates the panel's pinned desktop IDs while preserving the other settings.
pub fn set_dock(path: &Path, ids: &[String]) -> io::Result<()> {
    let value = if ids.is_empty() {
        "\"\"".to_owned()
    } else {
        ids.join(" ")
    };

    stilra_config::edit_file(path, "panel", &[("dock", value)])
        .map(|_| ())
        .map_err(io::Error::other)
}
