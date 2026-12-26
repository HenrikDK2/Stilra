//! XDG directories that hold icons.

use std::{
    env,
    path::{Path, PathBuf},
};

use stilra_os_api::xdg;

/// `XDG_DATA_HOME` first, then `XDG_DATA_DIRS`, highest priority first.
fn data_dirs() -> Vec<PathBuf> {
    xdg::data_home()
        .into_iter()
        .chain(xdg::data_dirs())
        .collect()
}

/// Directories that hold icon themes, highest priority first.
pub fn icon_dirs() -> Vec<PathBuf> {
    let legacy = xdg::home().map(|home| home.join(".icons"));

    legacy
        .into_iter()
        .chain(data_dirs().into_iter().map(|dir| dir.join("icons")))
        .chain(nix_profile_icons())
        .collect()
}

fn nix_profile_icons() -> impl Iterator<Item = PathBuf> {
    let user = env::var_os("USER").filter(|user| {
        let path = Path::new(user);
        path.file_name() == Some(user.as_os_str())
    });
    user.into_iter()
        .map(|user| {
            Path::new("/etc/profiles/per-user")
                .join(user)
                .join("share/icons")
        })
        .chain([PathBuf::from("/run/current-system/sw/share/icons")])
}

/// After all themes, try loose icons in the same roots, then pixmaps.
pub fn pixmap_dirs() -> Vec<PathBuf> {
    icon_dirs()
        .into_iter()
        .chain(data_dirs().into_iter().map(|dir| dir.join("pixmaps")))
        .collect()
}
