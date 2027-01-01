//! Locating executable commands, including AppImages and their embedded icons.
#![forbid(unsafe_code)]

mod appimage;
mod appimage_icon;
mod appimage_run;
mod appimage_squashfs;
mod appimage_tar;
pub use appimage::read_app_image_icon;
use stilra_desktop_api::ini;

use std::{
    collections::BTreeMap,
    ffi::OsStr,
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
};
use stilra_sys::fs::find_executable;
pub use stilra_sys::fs::is_executable;

/// Tests the filename suffix used to recognize AppImages for launching and previews.
///
/// ```text
/// use std::path::Path;
/// assert!(stilra_desktop_launch::is_app_image(Path::new("Editor.AppImage")));
/// ```
pub fn is_app_image(path: &Path) -> bool {
    path.extension() == Some(OsStr::new("AppImage"))
}

/// Recognizes an AppImage that may be started: a `.AppImage` file, or under any
/// other name a regular executable carrying the type 1 or 2 header.
/// Reads the file, so call it where blocking is acceptable.
///
/// ```no_run
/// use std::path::Path;
/// assert!(stilra_desktop_launch::is_app_image_file(Path::new("/home/me/Editor")));
/// ```
pub fn is_app_image_file(path: &Path) -> bool {
    if is_app_image(path) {
        path.is_file()
    } else {
        is_executable(path) && has_app_image_header(path)
    }
}

/// Whether the file says it is an AppImage, by name or content, executable or not.
/// Reads the file, so call it where blocking is acceptable.
///
/// ```no_run
/// use std::path::Path;
/// stilra_desktop_launch::looks_like_app_image(Path::new("/home/me/Editor"));
/// ```
pub fn looks_like_app_image(path: &Path) -> bool {
    path.is_file() && (is_app_image(path) || has_app_image_header(path))
}

/// Tests the content for the type 1 or 2 AppImage header, executable or not.
/// Follows links. Reads the file, so call it where blocking is acceptable.
///
/// ```no_run
/// use std::path::Path;
/// stilra_desktop_launch::has_app_image_header(Path::new("/home/me/Editor"));
/// ```
pub fn has_app_image_header(path: &Path) -> bool {
    let mut header = [0; 11];

    path.canonicalize()
        .and_then(|path| stilra_sys::fs::open_regular(&path))
        .is_ok_and(|file| file.read_exact_at(&mut header, 0).is_ok())
        && header.starts_with(b"\x7fELF")
        && matches!(&header[8..], b"AI\x01" | b"AI\x02")
}

/// Tests whether a regular file can be offered as a desktop launch.
///
/// ```
/// use std::path::Path;
/// use stilra_desktop_launch::is_runnable_file;
/// let can_run = is_runnable_file(Path::new("/home/me/Desktop/Editor.AppImage"));
/// ```
pub fn is_runnable_file(path: &Path) -> bool {
    if is_app_image(path) {
        path.is_file()
    } else {
        is_executable(path)
    }
}

/// Returns a command path as given, or finds an executable bare name in PATH.
///
/// ```
/// use stilra_desktop_launch::executable;
/// let editor = executable("editor");
/// ```
pub fn executable(word: &str) -> Option<PathBuf> {
    if word.contains('/') {
        return Some(PathBuf::from(word));
    }

    find_executable(
        word,
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    )
}

/// Resolves a batch of commands against one PATH, searching each bare name once.
///
/// ```
/// use stilra_desktop_launch::ExecutableSearch;
/// let mut search = ExecutableSearch::default();
/// let terminal = search.find("foot");
/// let editor = search.find("editor");
/// ```
pub struct ExecutableSearch {
    directories: Vec<PathBuf>,
    found: BTreeMap<String, Option<PathBuf>>,
}

impl Default for ExecutableSearch {
    fn default() -> Self {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut directories = Vec::<PathBuf>::new();

        for dir in std::env::split_paths(&path) {
            // perf-ok: bounded by the PATH entries, a handful.
            if !directories
                .iter()
                .any(|old| old.as_os_str() == dir.as_os_str())
            {
                directories.push(dir);
            }
        }

        Self {
            directories,
            found: BTreeMap::new(),
        }
    }
}

impl ExecutableSearch {
    pub fn find(&mut self, word: &str) -> Option<PathBuf> {
        if word.contains('/') {
            return Some(PathBuf::from(word));
        }

        if let Some(path) = self.found.get(word) {
            return path.clone();
        }

        let path = find_executable(word, &self.directories);

        self.found.insert(word.to_owned(), path.clone());

        path
    }

    /// Selects the default terminal with the same lookup batch as the other commands.
    pub fn default_terminal(&mut self) -> &'static str {
        terminal_name(|word| self.find(word))
    }
}

/// Selects Alacritty from PATH, falling back to foot.
///
/// ```
/// use stilra_desktop_launch::default_terminal;
/// let command = default_terminal();
/// ```
pub fn default_terminal() -> &'static str {
    terminal_name(executable)
}

fn terminal_name(find: impl FnOnce(&str) -> Option<PathBuf>) -> &'static str {
    if find("alacritty").is_some() {
        "alacritty"
    } else {
        "foot"
    }
}
