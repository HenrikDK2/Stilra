use std::{ffi::OsString, io, path::PathBuf, sync::Arc};

use files_core::Entries;
use stilra_os::mountinfo::Mount;
use stilra_sys::{
    fs::Space,
    inotify::{DirectoryWatch, WatchId},
};

use stilra_time::TimeZone;

use crate::{
    devices::{self, Drive},
    fileops::clipboard::{Clipboard, Request, Updated},
    listing::{self, Metadata},
    places::{self, Place},
    statvfs,
};

pub enum Task {
    Clipboard(Clipboard, Request),
    TimeZone,
    List(PathBuf),
    Complete(PathBuf),
    LinkTarget(PathBuf),
    Metadata(PathBuf, Vec<OsString>),
    Places(Option<PathBuf>),
    Devices(Vec<Mount>, Vec<String>),
    Space(PathBuf),
}

pub enum Loaded {
    Clipboard(io::Result<Updated>),
    TimeZone(Option<TimeZone>),
    Listed(io::Result<Entries>, Option<WatchId>),
    Completed(io::Result<Option<PathBuf>>),
    LinkTarget(PathBuf, bool),
    Metadata(Vec<(OsString, Option<Metadata>)>),
    Places(Vec<Place>, Vec<Place>, Vec<WatchId>),
    Devices(Vec<Drive>),
    Space(PathBuf, Option<Space>),
}

impl Task {
    pub fn run(self, watch: &Arc<DirectoryWatch>) -> Loaded {
        match self {
            Self::Clipboard(clipboard, request) => Loaded::Clipboard(clipboard.run(request)),
            Self::TimeZone => Loaded::TimeZone(TimeZone::load().ok()),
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
                let (places, bookmarks) = places::places(bookmark_file.clone());
                let watched = bookmark_file
                    .as_deref()
                    .and_then(std::path::Path::parent)
                    .and_then(|parent| watch.add(parent).ok())
                    .into_iter()
                    .chain(places::trash_files().and_then(|trash| watch.add(&trash).ok()))
                    .collect();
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
