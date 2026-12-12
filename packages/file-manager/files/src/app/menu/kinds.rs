use std::path::PathBuf;

use files_core::Column;

use super::{super::bindings::Action, Custom, commands};

#[derive(Clone, Copy)]
pub(in crate::app) enum MenuKind {
    Empty {
        show_sort: bool,
    },
    Context {
        press_serial: u32,
        runnable: bool,
    },
    Archive {
        source: Option<files_ops::fileops::Stamp>,
        press_serial: u32,
    },
    Folder,
    Place {
        empty_trash: bool,
    },
    Device,
    Bookmark {
        available: bool,
        press_serial: Option<u32>,
    },
    Sort,
    OpenWith,
    Applications,
    Editors,
}

pub(in crate::app) enum Command {
    NewWindow,
    Hidden(bool),
    SortMenu,
    Sort(Column),
    Terminal(Option<PathBuf>),
    Open(PathBuf),
    Run(PathBuf),
    Operation(Action),
    EmptyTrash,
    PasteInto(PathBuf),
    Extract(PathBuf, commands::ExtractAction),
    Compress(PathBuf),
    Flash(PathBuf),
    Bookmark(crate::app::sidebar::bookmarks::MenuAction, PathBuf),
    OpenWith(PathBuf),
    Editors(PathBuf),
    Custom(Custom, Option<PathBuf>, bool),
    Launch(stilra_desktop::DesktopEntry, PathBuf),
    Properties(PathBuf),
    DeviceProperties(PathBuf),
}
