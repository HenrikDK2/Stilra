use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use files_core::bookmarks::Bookmark;
use files_core::{Entries, Sort};
use stilra_app_runtime::profiling::Request as ProfileRequest;
use stilra_desktop_search::search::{Usage, remember};
use stilra_ui_core_paint::{Text, text::Style};

use stilra_os_api::xdg;
use stilra_os_files::mountinfo::Mount;
use stilra_sys::{
    fs::Space,
    inotify::{DirectoryEvent, DirectoryWatch, WatchId},
};

use stilra_time::TimeZone;

use crate::{
    devices::{self, Drive},
    fileops::clipboard::{Clipboard, Request, Updated},
    gvfs::{self, GvfsAction, GvfsDevice},
    listing::{self, Metadata},
    network,
    places::Place,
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
    /// An AppImage that is not executable: opened as search opens it.
    Document(Box<stilra_desktop_entries::Launch>),
    /// It cannot start; says why and what to do.
    Refused(String),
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
    CheckSave(PathBuf),
    CheckPicker(stilra_desktop_picker::file_picker::Mode, Vec<PathBuf>),
    PrepareDelete(u64, Vec<PathBuf>),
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
    /// Lists a folder in the order its view will ask for, stat'ing up to the inline limit.
    List(PathBuf, listing::Sizing, Sort),
    /// Lists with full metadata and remembered folder sizes, for a size-sorted view.
    ListSized(PathBuf, listing::Sizing, Sort),
    RememberFolder(PathBuf),
    ExpandPath(PathBuf, PathQuery),
    Complete(PathBuf, PathQuery),
    LinkTarget(PathBuf),
    Metadata(PathBuf, Vec<OsString>),
    Places(Option<PathBuf>),
    Devices(Vec<Mount>, Vec<String>),
    BusyDevice(Vec<PathBuf>),
    Space(PathBuf),
    GvfsDevices,
    GvfsAction(GvfsAction),
    NetworkList(network::Request),
    Thumbnail(thumb::Request),
    FlushThumbnails,
    LoadSizeCache(PathBuf),
    SaveSizeCache(PathBuf, crate::folder_size::CachedFolders),
    MeasureSources(u64, Vec<PathBuf>),
}

mod helpers;
mod icons;
mod save;

use helpers::{flush_thumbnails, load_places};

pub use icons::{ALL_SIDES, FileArt, IconTask, LIST_SIDES, Need, TILE_SIDES, TypeArt};

pub enum Loaded {
    SaveChecked(PathBuf, io::Result<bool>),
    PickerChecked(io::Result<Vec<PathBuf>>),
    DeletePrepared(u64, io::Result<Box<crate::fileops::Job>>),
    FileAction(PathBuf, FileAction),
    Archiver(String, bool),
    BookmarkEdited(BookmarkResult),
    Applications(PathBuf, ApplicationIntent, Box<crate::apps::Choices>),
    Clipboard(io::Result<Updated>),
    TimeZone(Option<TimeZone>),
    PreparedText(String, String, Box<Text>),
    FileSymbols(stilra_icons_themes::FileSymbols),
    TileSymbols(stilra_icons_themes::FileSymbols),
    FileTypes(Vec<TypeArt>, Need),
    Listed(io::Result<Entries>, Option<WatchId>, bool),
    FolderRemembered,
    PathExpanded(PathBuf, PathQuery),
    Completed(io::Result<Option<PathBuf>>, PathQuery),
    LinkTarget(PathBuf, bool),
    Metadata(Vec<(OsString, Option<Metadata>)>),
    Places(Vec<Place>, Vec<Place>, Vec<network::Entry>, Vec<PlaceWatch>),
    /// Drives, shares, and a line for the user when shares of missing folders ended.
    Devices(Vec<Drive>, Vec<devices::LocalShare>, Option<String>),
    BusyDevice(Option<String>),
    Space(PathBuf, Option<Space>),
    GvfsDevices(Vec<GvfsDevice>),
    GvfsAction(GvfsAction, io::Result<String>),
    NetworkList(network::Location, io::Result<Vec<network::Entry>>),
    Thumbnail(u64, thumb::Result),
    ThumbnailsFlushed(io::Result<()>),
    SizeCacheLoaded(Option<crate::folder_size::CachedFolders>),
    SizeCacheSaved(io::Result<()>),
    SourcesMeasured(u64, Option<u64>),
}

fn resolve_file_action(path: &Path, archive_only: bool) -> FileAction {
    if archive_only {
        FileAction::ArchiveOnly(crate::archiver::probe(path).map(|(_, stamp)| stamp))
    } else if crate::launcher::is_launcher(path) {
        crate::launcher::Launcher::load(path).map_or(FileAction::OpenWith, |entry| {
            FileAction::Launcher(Box::new(entry))
        })
    } else if stilra_desktop_entries::looks_like_app_image(path)
        && !stilra_desktop_entries::is_executable(path)
    {
        match stilra_desktop_entries::Launch::open_document(path) {
            Ok(launch) => FileAction::Document(Box::new(launch)),
            Err(error) => FileAction::Refused(error.to_string()),
        }
    } else if stilra_desktop_entries::is_runnable_file(path) {
        FileAction::Run {
            terminal: crate::fileops::terminal::stamp(path),
        }
    } else if let Some((_, stamp)) = crate::archiver::probe(path) {
        FileAction::Extract(stamp)
    } else {
        FileAction::OpenWith
    }
}

/// Sorting a huge folder here keeps the window responsive.
fn ordered_complete(
    listing: io::Result<(Entries, bool)>,
    sort: Sort,
) -> (io::Result<Entries>, bool) {
    match listing {
        Ok((mut entries, complete)) => {
            entries.order(sort);
            (Ok(entries), complete)
        }
        Err(error) => (Err(error), false),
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
            Self::CheckSave(path) => {
                let existing = save::existing_file(&path);
                Loaded::SaveChecked(path, existing)
            }
            Self::CheckPicker(mode, paths) => {
                Loaded::PickerChecked(mode.validate_selection(&paths, || false).map(|()| paths))
            }
            Self::PrepareDelete(id, paths) => {
                Loaded::DeletePrepared(id, crate::fileops::Job::prepare_delete(paths).map(Box::new))
            }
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
            Self::Thumbnail(request) => profile.measure("service:files-thumbnail", || {
                Loaded::Thumbnail(
                    request.generation,
                    thumb::Decoder::default().load(request, thumbnails),
                )
            }),
            Self::FlushThumbnails => Loaded::ThumbnailsFlushed(flush_thumbnails(thumbnails)),
            Self::LoadSizeCache(path) => {
                Loaded::SizeCacheLoaded(crate::folder_size::load_cache(&path))
            }
            Self::SaveSizeCache(path, folders) => {
                Loaded::SizeCacheSaved(crate::folder_size::save_cache(&path, &folders))
            }
            Self::List(path, sizing, sort) => {
                let id = watch.add(&path).ok();
                profile.measure("service:files-enumerate", || {
                    let (entries, complete) =
                        ordered_complete(listing::list_with_sizes(&path, &sizing), sort);
                    Loaded::Listed(entries, id, complete)
                })
            }
            Self::ListSized(path, sizing, sort) => {
                let id = watch.add(&path).ok();
                profile.measure("service:files-enumerate", || {
                    let (entries, complete) =
                        ordered_complete(listing::list_sized_complete(&path, &sizing), sort);
                    Loaded::Listed(entries, id, complete)
                })
            }
            Self::RememberFolder(path) => {
                remember(Usage::Path(&path));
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
            Self::Places(bookmark_file) => load_places(watch, bookmark_file),
            Self::Devices(mounts, hidden) => {
                let ended = devices::sharing::folders::refresh();
                let local = devices::local_shares(&mounts, &hidden);
                Loaded::Devices(devices::group(mounts, &hidden), local, ended)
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
            Self::MeasureSources(request, sources) => {
                Loaded::SourcesMeasured(request, crate::compress::measure_sources(&sources))
            }
        }
    }
}

#[cfg(test)]
mod open_tests;
