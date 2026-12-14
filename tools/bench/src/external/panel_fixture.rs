//! External panel benchmark filesystem policy for the shared icon fixture.

use crate::common::Result;
use crate::panel_assets::{self, CLASS_ICON, IconFiles, THEMES, Theme};
use std::fs;
use std::path::{Path, PathBuf};

pub use crate::panel_assets::{CENTER_X, DOCK, center};

fn io(path: &Path, error: std::io::Error) -> String {
    format!("{}: {error}", path.display())
}

fn write(path: &Path, bytes: impl AsRef<[u8]>) -> Result<()> {
    fs::write(path, bytes).map_err(|e| io(path, e))
}

fn make_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(|e| io(path, e))
}

fn theme(root: &Path, theme: &Theme) -> Result<PathBuf> {
    let folder = root.join("icons").join(theme.name);
    make_dir(&folder)?;
    make_dir(&folder.join(theme.directory))?;
    write(&folder.join("index.theme"), theme.index())?;

    Ok(folder)
}

fn icons(folder: &Path, files: &IconFiles) -> Result<()> {
    let bytes = files.bytes();

    for name in files.names {
        write(&folder.join(name), &bytes)?;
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
    make_dir(&applications)?;

    for entry in panel_assets::applications() {
        write(&applications.join(&*entry.name), entry.contents.as_bytes())?;
    }

    Ok(())
}
