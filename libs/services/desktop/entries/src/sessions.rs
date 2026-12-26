//! System Wayland session entries for display managers.

use crate::{DesktopEntry, Locale};
use std::{collections::BTreeMap, fs, path::PathBuf};

/// The stock Stilra session entry the compositor package installs as `stilra.desktop`.
pub const STILRA_SESSION: &str = include_str!("../../data/stilra.desktop");

/// Read visible Wayland sessions from system XDG and NixOS data directories.
/// Earlier directories take precedence for duplicate session IDs.
pub fn wayland_sessions() -> Vec<DesktopEntry> {
    let extra = [
        "/usr/share",
        "/run/current-system/sw/share",
        "/nix/var/nix/profiles/default/share",
    ];
    let dirs = stilra_os_api::xdg::data_dirs()
        .into_iter()
        .chain(extra.map(PathBuf::from));
    let locale = Locale::from_env();
    let mut entries = BTreeMap::new();

    for directory in dirs {
        let Ok(files) = fs::read_dir(directory.join("wayland-sessions")) else {
            continue;
        };

        for file in files.flatten() {
            if let Some(entry) = DesktopEntry::load(&file.path(), &locale) {
                entries.entry(entry.id.clone()).or_insert(entry);
            }
        }
    }

    entries
        .into_values()
        .filter(DesktopEntry::is_visible)
        .collect()
}
