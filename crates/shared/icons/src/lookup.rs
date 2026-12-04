//! Icon file search through the theme chain (freedesktop Icon Theme `FindIcon`).
//!
//! Misses are expensive (one `stat` per directory), so each theme is searched in two
//! passes: every `Applications` directory ranked by size, then directories of other
//! contexts only at the exact size.

use super::theme::{Directory, Theme};
use std::{
    cmp::Reverse,
    path::{Path, PathBuf},
};

/// Extensions tried in each directory; `xpm` is not supported.
const EXTENSIONS: [&str; 2] = ["png", "svg"];

/// Finds `name` for a logical `size` at `scale`: the closest directory of the first
/// theme that has the icon, then loose files in the pixmap directories.
pub fn find(
    chain: &[Theme],
    pixmaps: &[PathBuf],
    name: &str,
    size: u32,
    scale: u32,
) -> Option<PathBuf> {
    if name.is_empty() || name.contains('/') {
        return None;
    }

    let mut probe = Probe::new(name);

    chain
        .iter()
        .find_map(|theme| in_theme(theme, &mut probe, size, scale))
        .or_else(|| pixmaps.iter().find_map(|dir| probe.file_in(dir)))
}

/// Builds candidate paths in reused buffers.
struct Probe<'a> {
    name: &'a str,
    path: PathBuf,
    file_name: String,
}

impl<'a> Probe<'a> {
    fn new(name: &'a str) -> Self {
        Self {
            name,
            path: PathBuf::new(),
            file_name: String::new(),
        }
    }

    /// The first existing `<dir>/<name>.<extension>`.
    fn file_in(&mut self, dir: &Path) -> Option<PathBuf> {
        for extension in EXTENSIONS {
            self.file_name.clear();
            self.file_name.push_str(self.name);
            self.file_name.push('.');
            self.file_name.push_str(extension);
            self.path.clear();
            self.path.push(dir);
            self.path.push(&self.file_name);

            if self.path.is_file() {
                return Some(self.path.clone());
            }
        }

        None
    }

    fn directory(&mut self, theme: &Theme, directory: &Directory) -> Option<PathBuf> {
        theme
            .roots()
            .iter()
            .find_map(|root| self.file_in(&root.join(&directory.path)))
    }
}

fn in_theme(theme: &Theme, probe: &mut Probe, size: u32, scale: u32) -> Option<PathBuf> {
    let distance = |directory: &Directory| directory.distance(size, scale);
    let mut ranked: Vec<&Directory> = theme.directories.iter().collect();

    // Best match first: exact directories, then nearest sizes, larger preferred on ties.
    ranked.sort_by_key(|directory| {
        (
            distance(directory),
            directory.scale_penalty(scale),
            Reverse(directory.size),
        )
    });

    let applications = ranked
        .iter()
        .filter(|directory| directory.holds_applications());
    let others = ranked
        .iter()
        .filter(|directory| !directory.holds_applications() && distance(directory) == 0);

    applications
        .chain(others)
        .find_map(|directory| probe.directory(theme, directory))
}
