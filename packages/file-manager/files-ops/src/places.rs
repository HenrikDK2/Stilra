use std::{
    fs,
    path::{Path, PathBuf},
};

use files_core::bookmarks;
use stilra_os::xdg;

pub struct Place {
    pub name: String,
    pub path: PathBuf,
    pub available: bool,
    pub trash_count: Option<usize>,
}

pub fn places(bookmark_file: Option<PathBuf>) -> (Vec<Place>, Vec<Place>) {
    let mut places = Vec::new();

    if let Some(home) = xdg::home() {
        let config = xdg::config_home()
            .and_then(|path| fs::read_to_string(path.join("user-dirs.dirs")).ok())
            .unwrap_or_default();
        places.push(place("Home", home.clone()));

        for (variable, name) in [
            ("DESKTOP", "Desktop"),
            ("DOWNLOAD", "Downloads"),
            ("DOCUMENTS", "Documents"),
            ("MUSIC", "Music"),
            ("PICTURES", "Pictures"),
            ("VIDEOS", "Videos"),
            ("TEMPLATES", "Templates"),
            ("PUBLICSHARE", "Public"),
        ] {
            let path = xdg::parse_user_dir(&config, &home, &format!("XDG_{variable}_DIR"))
                .unwrap_or_else(|| home.join(name));
            if path != home && path.is_dir() {
                places.push(place(name, path));
            }
        }
    }

    if let Some(path) = trash_files() {
        let count = super::fileops::trash::roots()
            .into_iter()
            .flatten()
            .map(|root| root.count())
            .sum::<usize>();
        places.push(Place {
            trash_count: Some(count),
            ..place(format!("Trash ({count})"), path)
        });
    }

    let bookmarks = bookmark_file
        .and_then(|path| fs::read_to_string(path).ok())
        .map(|source| bookmarks::parse(&source))
        .unwrap_or_default()
        .into_iter()
        .map(|item| {
            let name = item.label.unwrap_or_else(|| {
                item.target
                    .file_name()
                    .unwrap_or(item.target.as_os_str())
                    .to_string_lossy()
                    .into_owned()
            });
            place(name, item.target)
        })
        .collect();

    (places, bookmarks)
}

pub fn trash_files() -> Option<PathBuf> {
    xdg::data_home().map(|directory| directory.join("Trash/files"))
}

/// Whether a Files location belongs to the home or mounted-volume Trash.
pub fn in_trash(path: &Path) -> bool {
    super::fileops::trash::contains(path)
}

fn place(name: impl Into<String>, path: PathBuf) -> Place {
    let available = Path::is_dir(&path);
    Place {
        name: name.into(),
        path,
        available,
        trash_count: None,
    }
}
