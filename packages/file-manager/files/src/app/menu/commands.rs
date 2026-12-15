use files_core::Column;
use stilra_app::ui::{
    IconKind,
    widgets::{MenuAction, MenuItem, PopupItem},
};

use super::super::sidebar::bookmarks::MenuAction as Bookmark;
use super::{super::bindings::Action, Command, MenuData, MenuKind};

pub(in crate::app) enum ExtractAction {
    Here(files_ops::fileops::Stamp),
    ChooseFolder(files_ops::fileops::Stamp),
    TrashArchive(files_ops::fileops::Stamp),
}

impl MenuKind {
    pub fn archive(
        press_serial: u32,
        source: Option<files_ops::fileops::Stamp>,
        shift: bool,
    ) -> Self {
        Self::Archive {
            source,
            shift,
            press_serial,
        }
    }

    pub fn context(
        press_serial: u32,
        runnable: bool,
        terminal: Option<files_ops::fileops::Stamp>,
        shift: bool,
    ) -> Self {
        Self::Context {
            press_serial,
            runnable,
            terminal,
            shift,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Choice<'a> {
    None,
    Application(&'a str),
    DefaultApplication,
    OtherApplication,
    Open,
    OpenWith,
    Edit,
    Custom(usize),
    Run,
    RunInTerminal,
    Cut,
    Copy,
    Rename,
    Trash,
    Delete,
    Compress,
    Share,
    ExtractHere,
    ExtractTrash,
    Flash,
    NewFolder,
    NewFile,
    Paste,
    PasteInto,
    Terminal,
    BookmarkCurrent,
    Bookmark,
    RenameBookmark,
    RemoveBookmark,
    NewWindow,
    Hidden,
    SortMenu,
    Sort(Column),
    EmptyTrash,
    Properties,
    DeviceProperties,
}

impl MenuData {
    pub fn choice(&self, action: MenuAction, hidden: bool) -> Option<Choice<'_>> {
        let MenuAction::Activate(index) = action else {
            return None;
        };

        let rows = self.declaration(hidden).rows();

        (index < rows.len()).then(|| rows.at(index).0)
    }

    pub fn command(&self, action: MenuAction, hidden: bool) -> Option<Command> {
        let path = || self.target.clone();

        Some(match self.choice(action, hidden)? {
            Choice::DefaultApplication => {
                let app = self.choices.as_ref()?.default.clone()?;
                Command::Launch(app, path()?)
            }
            Choice::Open => Command::Open(path()?),
            Choice::OpenWith => Command::OpenWith(path()?),
            Choice::Edit => match self.choices.as_ref()?.editors.as_slice() {
                [editor] => Command::Launch(editor.clone(), path()?),
                [] => return None,
                _ => Command::Editors(path()?),
            },
            Choice::Custom(index) => {
                let folder = matches!(self.kind, MenuKind::Folder { .. });
                Command::Custom(self.actions.get(index)?.clone(), path(), folder)
            }
            Choice::Run => Command::Run(path()?),
            Choice::RunInTerminal => {
                let MenuKind::Context {
                    runnable: true,
                    terminal: Some(stamp),
                    ..
                } = self.kind
                else {
                    return None;
                };
                Command::RunInTerminal(path()?, stamp)
            }
            Choice::Cut => Command::Operation(Action::Cut),
            Choice::Copy => Command::Operation(Action::Copy),
            Choice::Rename => Command::Operation(Action::Rename),
            Choice::Trash => Command::Operation(Action::Trash),
            Choice::Delete => Command::Operation(Action::Delete),
            Choice::Share => Command::Share(path()?),
            Choice::Compress => Command::Compress(path()?),
            choice @ (Choice::ExtractHere | Choice::ExtractTrash) => {
                let MenuKind::Archive {
                    source: Some(stamp),
                    ..
                } = self.kind
                else {
                    return None;
                };
                let action = if matches!(choice, Choice::ExtractHere) {
                    ExtractAction::Here(stamp)
                } else {
                    ExtractAction::TrashArchive(stamp)
                };
                Command::Extract(path()?, action)
            }
            Choice::Flash => Command::Flash(path()?),
            Choice::NewFolder => Command::Operation(Action::NewFolder),
            Choice::NewFile => Command::Operation(Action::NewFile),
            Choice::Paste => Command::Operation(Action::Paste),
            Choice::PasteInto => Command::PasteInto(path()?),
            Choice::Terminal => Command::Terminal(path()),
            Choice::BookmarkCurrent => Command::Operation(Action::Bookmark),
            Choice::Bookmark => Command::Bookmark(Bookmark::Add, path()?),
            Choice::RenameBookmark => Command::Bookmark(Bookmark::Rename, path()?),
            Choice::RemoveBookmark => Command::Bookmark(Bookmark::Remove, path()?),
            Choice::NewWindow => Command::NewWindow,
            Choice::Hidden => Command::Hidden(!hidden),
            Choice::SortMenu => Command::SortMenu,
            Choice::Sort(column) => Command::Sort(column),
            Choice::EmptyTrash => Command::EmptyTrash,
            Choice::Properties => Command::Properties(path()?),
            Choice::DeviceProperties => Command::DeviceProperties(path()?),
            Choice::None | Choice::Application(_) | Choice::OtherApplication => return None,
        })
    }
}

impl Choice<'_> {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Cut => "Cut",
            Self::Copy => "Copy",
            Self::Rename => "Rename",
            Self::Sort(Column::Name) => "Name",
            Self::Sort(Column::Size) => "Size",
            Self::Sort(Column::Modified) => "Modified",
            Self::Sort(Column::Type) => "Type",
            Self::Properties => "Properties",
            Self::NewFolder => "New folder",
            Self::NewFile => "New file",
            Self::Terminal => "Open in terminal",
            Self::BookmarkCurrent => "Bookmark this folder",
            Self::NewWindow => "New window",
            Self::Open => "Open",
            Self::Bookmark => "Bookmark",
            Self::EmptyTrash => "Empty Trash",
            Self::DeviceProperties => "Properties",
            Self::RenameBookmark => "Rename",
            Self::RemoveBookmark => "Remove from bookmarks",
            Self::Flash => "Flash to drive…",
            Self::Paste => "Paste",
            Self::PasteInto => "Paste into",
            Self::ExtractHere => "Extract",
            Self::ExtractTrash => "Extract and Trash Archive",
            Self::OpenWith => "Open With",
            Self::Edit => "Open in editor",
            Self::SortMenu => "Sort by",
            Self::Hidden => "Show hidden files",
            Self::Compress => "Compress",
            Self::Run => "Run",
            Self::RunInTerminal => "Run in terminal",
            _ => unreachable!("row label is supplied by its source"),
        }
    }

    pub(super) fn row(self) -> (Self, MenuItem<'static>) {
        (self, MenuItem::Row(self.label()))
    }

    pub(super) fn enabled_row(self, enabled: bool) -> (Self, MenuItem<'static>) {
        if enabled {
            self.row()
        } else {
            (self, MenuItem::Disabled(self.label()))
        }
    }

    pub(super) fn submenu(self) -> (Self, MenuItem<'static>) {
        (self, MenuItem::Submenu(self.label()))
    }

    pub(super) fn decorate(self, item: MenuItem<'static>) -> PopupItem<'static> {
        let (label, enabled, submenu, checked) = match item {
            MenuItem::Row(label) => (label, true, false, false),
            MenuItem::Submenu(label) => (label, true, true, false),
            MenuItem::Disabled(label) => (label, false, false, false),
            MenuItem::Toggle(label, checked) => (label, true, false, checked),
            _ => unreachable!("popup declaration contains a form control"),
        };

        let (label, shortcut) = label
            .split_once("    ")
            .map_or((label, ""), |(label, shortcut)| {
                (label, shortcut.trim_start())
            });
        let mut row = PopupItem::new(label).enabled(enabled).shortcut(shortcut);

        if submenu {
            row = row.submenu();
        }

        row.section = matches!(
            self,
            Self::Cut
                | Self::Trash
                | Self::Properties
                | Self::DeviceProperties
                | Self::ExtractHere
                | Self::Terminal
                | Self::Hidden
                | Self::Compress
                | Self::EmptyTrash
        );
        row.destructive = matches!(
            self,
            Self::Trash
                | Self::ExtractTrash
                | Self::Delete
                | Self::RemoveBookmark
                | Self::EmptyTrash
        );

        let (icon, shortcut) = match self {
            Self::Open => (IconKind::Folder, "Enter"),
            Self::OpenWith => (IconKind::GridLauncher, ""),
            Self::Edit => (IconKind::Edit, ""),
            Self::Run => (IconKind::Run, "Enter"),
            Self::RunInTerminal => (IconKind::Terminal, ""),
            Self::Cut => (IconKind::Cut, "Ctrl+X"),
            Self::Copy => (IconKind::Copy, "Ctrl+C"),
            Self::Paste | Self::PasteInto => (IconKind::Clipboard, "Ctrl+V"),
            Self::Rename | Self::RenameBookmark => (IconKind::Edit, "F2"),
            Self::Trash => (IconKind::Trash, "Delete"),
            Self::EmptyTrash | Self::ExtractTrash => (IconKind::Trash, ""),
            Self::Delete | Self::RemoveBookmark => (IconKind::Close, shortcut),
            Self::Share => (IconKind::Ethernet, ""),
            Self::Compress | Self::ExtractHere => (IconKind::Archive, ""),
            Self::Properties | Self::DeviceProperties => (IconKind::Properties, "Alt+Enter"),
            Self::NewFolder => (IconKind::NewFolder, "Ctrl+Shift+N"),
            Self::NewFile => (IconKind::File, ""),
            Self::Terminal => (IconKind::Terminal, "Ctrl+Alt+T"),
            Self::Bookmark | Self::BookmarkCurrent => (IconKind::Bookmark, ""),
            Self::NewWindow => (IconKind::NewWindow, "Ctrl+N"),
            Self::Hidden if checked => (IconKind::Check, "Ctrl+H"),
            Self::Hidden => return row.shortcut("Ctrl+H"),
            Self::SortMenu => (IconKind::Sort, ""),
            Self::Flash => (IconKind::Drive, ""),
            _ => return row,
        };

        row.symbol(icon).shortcut(shortcut)
    }
}
