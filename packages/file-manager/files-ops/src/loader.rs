use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use files_core::Entries;
use files_core::bookmarks::Bookmark;
use stilra_app::{
    profiling::Request as ProfileRequest,
    ui::{Text, text::Style},
};

use stilra_os::{mountinfo::Mount, xdg};
use stilra_sys::{
    fs::Space,
    inotify::{DirectoryEvent, DirectoryWatch, WatchId},
};

use stilra_time::TimeZone;

use crate::{
    devices::{self, Drive, sharing},
    fileops::clipboard::{Clipboard, Request, Updated},
    gvfs::{self, GvfsAction, GvfsDevice},
    listing::{self, Metadata},
    network,
    places::{self, Place},
    thumb,
};

pub type BookmarkResult = io::Result<Option<(usize, Bookmark)>>;

pub enum FileAction {
    Launcher(Box<crate::launcher::Launcher>),
    Run {
        terminal: Option<crate::fileops::Stamp>,
    },
    Extract(crate::fileops::Stamp),
    OpenWith,
    ArchiveOnly(Option<crate::fileops::Stamp>),
}

#[derive(Clone, Copy)]
pub enum ApplicationIntent {
    Menu,
    Open,
    OpenArchive(crate::fileops::Stamp),
}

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

pub struct PathQuery {
    pub request: u64,
    pub value: String,
    pub complete: bool,
}

pub enum Task {
    FileAction {
        path: PathBuf,
        archive_only: bool,
    },
    Archiver(String),
    BookmarkEdit(Box<dyn FnOnce() -> BookmarkResult + Send>),
    Applications(PathBuf, ApplicationIntent, Option<String>),
    Clipboard(Clipboard, Request),
    TimeZone,
    PrepareText(String, String, &'static str, Style),
    FileSymbols,
    TileSymbols,
    /// Types lookup keys (`.ext` or a whole name) and resolves their icon art.
    FileTypes(Vec<String>),
    List(PathBuf),
    /// Lists with metadata and remembered folder sizes, for a size-sorted view.
    ListSized(PathBuf, listing::Sizing),
    RememberFolder(PathBuf),
    ExpandPath(PathBuf, PathQuery),
    Complete(PathBuf, PathQuery),
    LinkTarget(PathBuf),
    Metadata(PathBuf, Vec<OsString>),
    Places(Option<PathBuf>),
    Devices(Vec<Mount>, Vec<String>),
    Sharing(PathBuf, sharing::Action, Vec<String>),
    BusyDevice(Vec<PathBuf>),
    Space(PathBuf),
    GvfsDevices,
    GvfsAction(GvfsAction),
    NetworkList(network::Request),
    Thumbnail(thumb::Request),
    FlushThumbnails,
}

/// Sides of theme art loaded per type: list rows and the 64/74/92 px tiles.
const TYPE_ART_SIDES: [u32; 4] = [48, 64, 74, 92];

pub use stilra_icons::FileArt;

/// What a type key resolved to; `art` is absent when the theme has none.
pub struct TypeArt {
    pub key: String,
    pub category: stilra_desktop::FileCategory,
    pub art: Option<stilra_icons::FileArt>,
}

/// Looks keys up in the shared MIME database, loaded once for this process.
fn resolve_types(keys: Vec<String>) -> Vec<TypeArt> {
    static GLOBS: std::sync::OnceLock<stilra_desktop::MimeGlobs> = std::sync::OnceLock::new();
    let globs = GLOBS.get_or_init(stilra_desktop::MimeGlobs::installed);
    let types: Vec<_> = keys
        .iter()
        .map(|key| {
            // `.ext` keys stand for any file with that extension.
            let name = if key.starts_with('.') && key.len() > 1 {
                format!("x{key}")
            } else {
                key.clone()
            };
            globs.file_type(&name)
        })
        .collect();
    let chains: Vec<_> = types.iter().map(|kind| kind.icons.clone()).collect();
    let mut art = stilra_icons::FileArt::load(&chains, &TYPE_ART_SIDES);

    keys.into_iter()
        .zip(types)
        .enumerate()
        .map(|(index, (key, kind))| TypeArt {
            key,
            category: kind.category,
            art: art
                .iter()
                .position(|(chain, _)| *chain == index)
                .map(|found| art.swap_remove(found).1),
        })
        .collect()
}

pub enum Loaded {
    FileAction(PathBuf, FileAction),
    Archiver(String, bool),
    BookmarkEdited(BookmarkResult),
    Applications(PathBuf, ApplicationIntent, Box<crate::apps::Choices>),
    Clipboard(io::Result<Updated>),
    TimeZone(Option<TimeZone>),
    PreparedText(String, String, Box<Text>),
    FileSymbols(stilra_icons::FileSymbols),
    TileSymbols(stilra_icons::FileSymbols),
    FileTypes(Vec<TypeArt>),
    Listed(io::Result<Entries>, Option<WatchId>),
    FolderRemembered,
    PathExpanded(PathBuf, PathQuery),
    Completed(io::Result<Option<PathBuf>>, PathQuery),
    LinkTarget(PathBuf, bool),
    Metadata(Vec<(OsString, Option<Metadata>)>),
    Places(Vec<Place>, Vec<Place>, Vec<network::Entry>, Vec<PlaceWatch>),
    Devices(Vec<Drive>, Vec<devices::LocalShare>),
    Sharing(
        PathBuf,
        sharing::Action,
        Result<sharing::Status, sharing::Error>,
    ),
    BusyDevice(Option<String>),
    Space(PathBuf, Option<Space>),
    GvfsDevices(Vec<GvfsDevice>),
    GvfsAction(GvfsAction, io::Result<String>),
    NetworkList(network::Location, io::Result<Vec<network::Entry>>),
    Thumbnail(thumb::Result),
    ThumbnailsFlushed,
}

fn resolve_file_action(path: &Path, archive_only: bool) -> FileAction {
    if archive_only {
        FileAction::ArchiveOnly(crate::archiver::probe(path).map(|(_, stamp)| stamp))
    } else if crate::launcher::is_launcher(path) {
        crate::launcher::Launcher::load(path).map_or(FileAction::OpenWith, |entry| {
            FileAction::Launcher(Box::new(entry))
        })
    } else if stilra_desktop::is_runnable_file(path) {
        FileAction::Run {
            terminal: crate::fileops::terminal::stamp(path),
        }
    } else if let Some((_, stamp)) = crate::archiver::probe(path) {
        FileAction::Extract(stamp)
    } else {
        FileAction::OpenWith
    }
}

impl Task {
    pub(crate) fn run(
        self,
        profile: ProfileRequest,
        watch: &Arc<DirectoryWatch>,
        thumbnails: &Mutex<thumb::Loader>,
    ) -> Loaded {
        match self {
            Self::FileAction { path, archive_only } => {
                let action = resolve_file_action(&path, archive_only);
                Loaded::FileAction(path, action)
            }
            Self::Archiver(command) => {
                let found = crate::archiver::executable(command.as_ref()).is_some();
                Loaded::Archiver(command, found)
            }
            Self::BookmarkEdit(edit) => Loaded::BookmarkEdited(edit()),
            Self::Applications(path, open, editor) => {
                let choices = crate::apps::Choices::resolve(
                    &path,
                    editor.as_deref(),
                    matches!(open, ApplicationIntent::Open),
                );
                Loaded::Applications(path, open, Box::new(choices))
            }
            Self::Clipboard(clipboard, request) => Loaded::Clipboard(clipboard.run(request)),
            Self::TimeZone => Loaded::TimeZone(TimeZone::load().ok()),
            Self::PrepareText(font, mono, sample, style) => {
                let mut text = Box::new(Text::new(&font, &mono));
                text.measure(sample, style);
                Loaded::PreparedText(font, mono, text)
            }
            Self::FileSymbols => Loaded::FileSymbols(stilra_icons::FileSymbols::load()),
            Self::TileSymbols => Loaded::TileSymbols(stilra_icons::FileSymbols::load_tiles()),
            Self::FileTypes(keys) => Loaded::FileTypes(resolve_types(keys)),
            Self::Thumbnail(request) => profile.measure("service:files-thumbnail", || {
                Loaded::Thumbnail(thumbnails.lock().unwrap().load(request))
            }),
            Self::FlushThumbnails => {
                thumbnails.lock().unwrap().flush();
                Loaded::ThumbnailsFlushed
            }
            Self::List(path) => {
                let id = watch.add(&path).ok();
                profile.measure("service:files-enumerate", || {
                    Loaded::Listed(listing::list(&path), id)
                })
            }
            Self::ListSized(path, sizing) => {
                let id = watch.add(&path).ok();
                profile.measure("service:files-enumerate", || {
                    Loaded::Listed(listing::list_sized(&path, &sizing), id)
                })
            }
            Self::RememberFolder(path) => {
                stilra_desktop::search::remember(stilra_desktop::search::Usage::Path(&path));
                Loaded::FolderRemembered
            }
            Self::ExpandPath(current, query) => {
                Loaded::PathExpanded(xdg::resolve_path(&query.value, &current), query)
            }
            Self::Complete(path, query) => Loaded::Completed(listing::complete(&path), query),
            Self::LinkTarget(path) => {
                let directory = path.is_dir();
                Loaded::LinkTarget(path, directory)
            }
            Self::Metadata(path, names) => profile.measure("service:files-stat", || {
                Loaded::Metadata(listing::metadata(path, names))
            }),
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
                let (places, bookmarks, saved) = places::places(bookmark_file);
                Loaded::Places(places, bookmarks, saved, watched)
            }
            Self::Sharing(path, action, hidden) => {
                let result = sharing::perform(&path, &action, &hidden);
                Loaded::Sharing(path, action, result)
            }
            Self::Devices(mounts, hidden) => {
                let local = devices::local_shares(&mounts, &hidden);
                Loaded::Devices(devices::group(mounts, &hidden), local)
            }
            Self::BusyDevice(points) => Loaded::BusyDevice(devices::blocking_process(&points)),
            Self::Space(path) => {
                let space = gvfs::read_space(&path);
                Loaded::Space(path, space)
            }
            Self::GvfsDevices => Loaded::GvfsDevices(gvfs::discover()),
            Self::GvfsAction(action) => Loaded::GvfsAction(action.clone(), gvfs::perform(&action)),
            Self::NetworkList(request) => {
                let result = network::list(&request);
                Loaded::NetworkList(request.location, result)
            }
        }
    }
}
