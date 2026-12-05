//! Saves app pins in the shared configuration.

use std::{io, path::Path};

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
