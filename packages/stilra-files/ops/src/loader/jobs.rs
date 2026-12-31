//! Loader worker jobs: reading places with their watches and flushing thumbnails.

use std::{path::PathBuf, sync::Mutex};

use stilra_sys::inotify::DirectoryWatch;

use super::{Loaded, PlaceWatch};
use crate::{places, thumb};

pub(super) fn load_places(watch: &DirectoryWatch, bookmark_file: Option<PathBuf>) -> Loaded {
    let watched = bookmark_file
        .as_deref()
        .and_then(|file| PlaceWatch::bookmark(watch, file))
        .into_iter()
        .chain(places::trash_files().and_then(|trash| {
            watch
                .add(&trash)
                .ok()
                .map(|id| PlaceWatch { id, name: None })
        }))
        .collect();
    let (places, bookmarks, saved) = places::places(bookmark_file);
    Loaded::Places(places, bookmarks, saved, watched)
}

pub(super) fn flush_thumbnails(thumbnails: &Mutex<thumb::Loader>) -> std::io::Result<()> {
    thumbnails
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .flush()
}
