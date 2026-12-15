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
        terminal: Option<files_ops::fileops::Stamp>,
        shift: bool,
    },
    Archive {
        source: Option<files_ops::fileops::Stamp>,
        shift: bool,
        press_serial: u32,
    },
    Folder {
        sharing: Option<bool>,
        shift: bool,
    },
    Place {
        empty_trash: bool,
    },
    LocalShare,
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

impl MenuKind {
    pub(super) fn popup_width(self, measured: i32, available: u32) -> u32 {
        // Preserve the original 272 px card independently of which actions are shown.
        const ITEM_WIDTH: i32 = 272 + 2 * stilra_app::ui::widgets::Menu::POPUP_SHADOW;
        match self {
            Self::Folder { .. } | Self::Context { .. } | Self::Archive { .. } => {
                (measured.max(ITEM_WIDTH) as u32).min(available.max(1))
            }
            _ => measured as u32,
        }
    }
}

pub(in crate::app) enum Command {
    NewWindow,
    Hidden(bool),
    SortMenu,
    Sort(Column),
    Terminal(Option<PathBuf>),
    Open(PathBuf),
    Run(PathBuf),
    RunInTerminal(PathBuf, files_ops::fileops::Stamp),
    Operation(Action),
    EmptyTrash,
    PasteInto(PathBuf),
    Extract(PathBuf, commands::ExtractAction),
    Compress(PathBuf),
    Share(PathBuf),
    Flash(PathBuf),
    Bookmark(crate::app::sidebar::bookmarks::MenuAction, PathBuf),
    OpenWith(PathBuf),
    Editors(PathBuf),
    Custom(Custom, Option<PathBuf>, bool),
    Launch(stilra_desktop::DesktopEntry, PathBuf),
    Properties(PathBuf),
    DeviceProperties(PathBuf),
}

impl super::App {
    pub(in crate::app) fn folder_menu(&self, path: &std::path::Path) -> MenuKind {
        let eligible = self.picker.is_none()
            && !self.ops.picking_folder()
            && self.list.entries.selection().nth(1).is_none()
            && !files_ops::places::in_trash(path)
            && files_ops::devices::sharing::local(
                path,
                &self.mounts.snapshot(),
                &self.settings.hidden_mounts,
            );
        // Retain the original gesture while editor lookup runs.
        MenuKind::Folder {
            sharing: eligible.then(|| self.sidebar.shared_folder(path)),
            shift: self.input.mods.shift(),
        }
    }
}
