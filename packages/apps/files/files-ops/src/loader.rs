use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use files_core::Entries;
use files_core::bookmarks::Bookmark;
use stilra_os::mountinfo::Mount;
use stilra_sys::{
    fs::Space,
    inotify::{DirectoryEvent, DirectoryWatch, WatchId},
};

use stilra_time::TimeZone;

use crate::{
    devices::{self, Drive},
    fileops::clipboard::{Clipboard, Request, Updated},
    listing::{self, Metadata},
    places::{self, Place},
    statvfs, thumb,
};

pub type BookmarkResult = io::Result<Option<(usize, Bookmark)>>;

pub struct PlaceWatch {
    pub id: WatchId,
    name: Option<OsString>,
}

impl PlaceWatch {
    pub fn sees(&self, event: &DirectoryEvent<'_>) -> bool {
        event.watch == Some(self.id)
            && (event.directory_changed()
                || self.name.is_none()
                || self.name.as_deref() == event.name)
    }

    fn bookmark(watch: &DirectoryWatch, file: &Path) -> Option<Self> {
        let mut child = file;

        for parent in file.ancestors().skip(1) {
            if let Ok(id) = watch.add(parent) {
                return Some(Self {
                    id,
                    name: child.file_name().map(OsString::from),
                });
            }

            child = parent;
        }

        None
    }
}

pub enum Task {
    BookmarkEdit(Box<dyn FnOnce() -> BookmarkResult + Send>),
    Applications(PathBuf, bool),
    Properties(PathBuf, Option<Arc<crate::properties::PropertyWatch>>),
    Clipboard(Clipboard, Request),
    TimeZone,
    List(PathBuf),
    Complete(PathBuf),
    LinkTarget(PathBuf),
    Metadata(PathBuf, Vec<OsString>),
    Places(Option<PathBuf>),
    Devices(Vec<Mount>, Vec<String>),
    Space(PathBuf),
    Thumbnail(thumb::Request),
    FlushThumbnails,
}

pub enum Loaded {
    BookmarkEdited(BookmarkResult),
    Applications(PathBuf, bool, Box<crate::apps::Choices>),
    Properties(io::Result<crate::properties::Properties>),
    Clipboard(io::Result<Updated>),
    TimeZone(Option<TimeZone>),
    Listed(io::Result<Entries>, Option<WatchId>),
    Completed(io::Result<Option<PathBuf>>),
    LinkTarget(PathBuf, bool),
    Metadata(Vec<(OsString, Option<Metadata>)>),
    Places(Vec<Place>, Vec<Place>, Vec<PlaceWatch>),
    Devices(Vec<Drive>),
    Space(PathBuf, Option<Space>),
    Thumbnail(thumb::Result),
    ThumbnailsFlushed,
}

impl Task {
    pub(crate) fn run(
        self,
        watch: &Arc<DirectoryWatch>,
        thumbnails: &Mutex<thumb::Loader>,
    ) -> Loaded {
        match self {
            Self::BookmarkEdit(edit) => Loaded::BookmarkEdited(edit()),
            Self::Applications(path, open) => {
                let choices = crate::apps::Choices::load(&path);
                Loaded::Applications(path, open, Box::new(choices))
            }
            Self::Properties(path, watch) => {
                Loaded::Properties(crate::properties::Properties::read(&path, watch))
            }
            Self::Clipboard(clipboard, request) => Loaded::Clipboard(clipboard.run(request)),
            Self::TimeZone => Loaded::TimeZone(TimeZone::load().ok()),
            Self::Thumbnail(request) => Loaded::Thumbnail(thumbnails.lock().unwrap().load(request)),
            Self::FlushThumbnails => {
                thumbnails.lock().unwrap().flush();
                Loaded::ThumbnailsFlushed
            }
            Self::List(path) => {
                let id = watch.add(&path).ok();
                Loaded::Listed(listing::list(&path), id)
            }
            Self::Complete(path) => Loaded::Completed(listing::complete(&path)),
            Self::LinkTarget(path) => {
                let directory = path.is_dir();
                Loaded::LinkTarget(path, directory)
            }
            Self::Metadata(path, names) => Loaded::Metadata(listing::metadata(path, names)),
            Self::Places(bookmark_file) => {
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
                let (places, bookmarks) = places::places(bookmark_file);
                Loaded::Places(places, bookmarks, watched)
            }
            Self::Devices(mounts, hidden) => Loaded::Devices(devices::group(mounts, &hidden)),
            Self::Space(path) => {
                let space = statvfs::read(&path).ok();
                Loaded::Space(path, space)
            }
        }
    }
}
