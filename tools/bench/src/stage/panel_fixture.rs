//! Startup benchmark filesystem policy for the shared panel icon fixture.

use crate::common::Result;
use crate::panel_assets::{self, CLASS_ICON, IconFiles, THEMES, Theme};
use std::fs;
use std::path::{Path, PathBuf};

pub use crate::panel_assets::DOCK;
pub const CENTER_X: i64 = panel_assets::CENTER_X as i64;

pub fn center(index: i64) -> i64 {
    panel_assets::FIRST_CENTER_Y as i64 + panel_assets::TILE_STEP as i64 * index
}

fn theme(root: &Path, theme: &Theme) -> Result<PathBuf> {
    let folder = root.join("icons").join(theme.name);
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    fs::create_dir_all(folder.join(theme.directory)).map_err(|e| e.to_string())?;
    fs::write(folder.join("index.theme"), theme.index()).map_err(|e| e.to_string())?;

    Ok(folder)
}

fn put(path: PathBuf, data: impl AsRef<[u8]>) -> Result<()> {
    fs::write(&path, data).map_err(|e| format!("{}: {e}", path.display()))
}

fn icons(folder: &Path, files: &IconFiles) -> Result<()> {
    let bytes = files.bytes();

    for name in files.names {
        put(folder.join(name), &bytes)?;
    }

    Ok(())
}

pub fn fixture(root: &Path) -> Result<()> {
    for spec in &THEMES {
        let folder = theme(root, spec)?;

        for files in spec.icons {
            icons(&folder, files)?;
        }
    }

    icons(root, &CLASS_ICON)?;
    let applications = root.join("applications");
    fs::create_dir(&applications).map_err(|e| e.to_string())?;

    for entry in panel_assets::applications() {
        put(applications.join(&*entry.name), entry.contents.as_bytes())?;
    }

    Ok(())
}

#[cfg(test)]
mod tests;
