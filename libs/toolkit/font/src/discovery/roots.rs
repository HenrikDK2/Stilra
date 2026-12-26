//! Font directories searched for the shared index.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use stilra_os_api::xdg;

/// NixOS fontconfig cache listing font store paths.
const NIXOS_FONT_CONFIG: &str = "/etc/fonts/conf.d/00-nixos-cache.conf";

/// Font roots of the NixOS system and default profiles.
const SYSTEM_PROFILE_ROOTS: [&str; 3] = [
    "/run/current-system/sw/share/X11/fonts",
    "/run/current-system/sw/share/fonts",
    "/nix/var/nix/profiles/default/share/fonts",
];

/// User, XDG, NixOS and profile font directories, in search order.
pub(super) fn font_roots(home: Option<&Path>) -> Vec<PathBuf> {
    let mut roots = Vec::new();

    if let Some(home) = home {
        roots.push(home.join(".local/share/fonts"));
        roots.push(home.join(".nix-profile/share/fonts"));
        roots.push(home.join(".local/state/nix/profiles/profile/share/fonts"));
    }

    if let Some(data_home) = xdg::data_home() {
        roots.push(data_home.join("fonts"));
    }

    roots.extend(nixos_store_roots());

    // Wrappers add icon and MIME paths to XDG_DATA_DIRS. Only real font
    // directories should change the shared cache key between applications.
    roots.extend(
        xdg::data_dirs()
            .into_iter()
            .map(|dir| dir.join("fonts"))
            .filter(|root| root.is_dir()),
    );
    roots.extend(SYSTEM_PROFILE_ROOTS.map(PathBuf::from));

    if let Some(profiles) = env::var_os("NIX_PROFILES") {
        roots.extend(
            profiles
                .to_string_lossy()
                .split_whitespace()
                .map(|profile| Path::new(profile).join("share/fonts")),
        );
    }

    roots
}

/// NixOS can expose system fonts only through its generated list of store
/// roots, without linking them into the system profile.
fn nixos_store_roots() -> Vec<PathBuf> {
    let Ok(config) = fs::read_to_string(NIXOS_FONT_CONFIG) else {
        return Vec::new();
    };

    config
        .split("<dir>")
        .skip(1)
        .filter_map(|directory| directory.split_once("</dir>"))
        .map(|(path, _)| path)
        .filter(|path| path.starts_with("/nix/store/"))
        .map(|path| PathBuf::from(path).join("share/fonts"))
        .collect()
}
