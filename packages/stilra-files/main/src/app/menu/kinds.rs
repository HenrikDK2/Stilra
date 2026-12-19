use std::path::PathBuf;

use files_core::Column;
use stilra_app::ui::{
    IconKind, Scale, Text,
    widgets::{Menu, PopupItem},
};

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
    /// The kind with its Shift alternates switched on or off; kinds without any are unchanged.
    pub(in crate::app) fn with_shift(self, held: bool) -> Self {
        match self {
            Self::Context {
                press_serial,
                runnable,
                terminal,
                ..
            } => Self::Context {
                press_serial,
                runnable,
                terminal,
                shift: held,
            },
            Self::Archive {
                source,
                press_serial,
                ..
            } => Self::Archive {
                source,
                shift: held,
                press_serial,
            },
            Self::Folder { sharing, .. } => Self::Folder {
                sharing,
                shift: held,
            },
            other => other,
        }
    }

    pub(in crate::app) fn shift(self) -> Option<bool> {
        match self {
            Self::Context { shift, .. }
            | Self::Archive { shift, .. }
            | Self::Folder { shift, .. } => Some(shift),
            _ => None,
        }
    }

    /// Item menus and the Open With list never get narrower than the widest row they used to
    /// show: the "Delete permanently" row with its "Shift+Delete" hint, and "Other application…".
    /// Both menus lost those rows, so measure them at the live scale; a fixed width only fits
    /// one scale's rounding. `leading` says whether the menu's own rows have icons.
    pub(super) fn popup_floor(self, text: &mut Text, scale: Scale, leading: bool) -> i32 {
        const ELLIPSIS: char = '\u{2026}';
        let measure = |text: &mut Text, label: &str, shortcut: &str| {
            Menu::popup_size(text, scale, 1, |_| {
                let row = PopupItem::new(label).shortcut(shortcut);
                if leading {
                    row.symbol(IconKind::File)
                } else {
                    row
                }
            })
            .0
        };

        match self {
            Self::Folder { .. } | Self::Context { .. } => {
                measure(text, "Delete permanently", "Shift+Delete")
            }
            Self::Archive { .. } => measure(text, "Delete permanently", "Shift+Delete")
                .max(measure(text, "Extract and Trash Archive", "Shift")),
            Self::Applications => {
                let label = format!("Other application{ELLIPSIS}");
                measure(text, &label, "")
            }
            _ => 0,
        }
    }

    pub(super) fn popup_width(self, measured: i32, floor: i32, available: u32) -> u32 {
        match self {
            Self::Folder { .. }
            | Self::Context { .. }
            | Self::Archive { .. }
            | Self::Applications => (measured.max(floor) as u32).min(available.max(1)),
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
