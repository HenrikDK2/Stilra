//! Manual check against an installed icon theme; skips when none is found.
//!
//! Set `SVG_THEME_DIR` to a directory of `.svg` files, or install Papirus-Dark under
//! an `XDG_DATA_DIRS` entry. Run with `--nocapture` to see the render cost.

use std::{fs, path::PathBuf, time::Instant};

const SIZE: u32 = 48;
const MAX_FILES: usize = 400;

fn theme_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("SVG_THEME_DIR") {
        return Some(dir.into());
    }

    let data_dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_default();

    data_dirs
        .split(':')
        .map(|dir| PathBuf::from(dir).join("icons/Papirus-Dark/48x48/apps"))
        .find(|dir| dir.is_dir())
}

#[test]
fn installed_theme_icons_render() {
    let Some(dir) = theme_dir() else {
        eprintln!("skipped: no installed icon theme");

        return;
    };

    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "svg"))
        .collect();
    files.sort();
    files.truncate(MAX_FILES);

    let mut rendered = 0;
    let mut failures = Vec::new();
    let start = Instant::now();

    for path in &files {
        let source = fs::read_to_string(path).unwrap();

        match shared_svg::render(&source, SIZE, SIZE) {
            Ok(pixmap) if pixmap.pixels.iter().any(|pixel| pixel >> 24 != 0) => rendered += 1,
            Ok(_) => failures.push(format!("{}: blank", path.display())),
            Err(error) => failures.push(format!("{}: {error}", path.display())),
        }
    }

    let per_icon = start.elapsed() / files.len().max(1) as u32;
    eprintln!(
        "{rendered}/{} icons at {SIZE} px, {per_icon:?} each",
        files.len()
    );
    assert!(failures.len() * 50 <= files.len(), "{failures:#?}");
}
