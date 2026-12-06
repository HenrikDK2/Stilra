use files_core::Column;
use stilra_app::ui::widgets::{MenuAction, MenuItem};

use super::{Action, Command, MenuKind, PopupMenu};

impl PopupMenu {
    pub(super) fn items(&self, hidden: bool) -> ([MenuItem<'static>; 11], usize) {
        let blank = MenuItem::Row("");
        let mut items = [blank; 11];
        let paste = MenuItem::Row;

        let [trash, delete] = self.removal;

        let extract = if matches!(self.kind, MenuKind::Archive(true, _)) {
            MenuItem::Row
        } else {
            MenuItem::Disabled
        };

        let values: &[MenuItem<'static>] = match self.kind {
            MenuKind::Archive(..) => &[
                extract("Extract here"),
                extract("Extract to folder…"),
                MenuItem::Row("Cut"),
                MenuItem::Row("Copy"),
                MenuItem::Row("Rename"),
                trash,
                delete,
                MenuItem::Submenu("Open with"),
            ],
            MenuKind::Sort => &[
                MenuItem::Row("Name"),
                MenuItem::Row("Size"),
                MenuItem::Row("Modified"),
                MenuItem::Row("Type"),
            ],
            MenuKind::Context(_, runnable) => &[
                MenuItem::Row(if runnable { "Run" } else { "Open" }),
                MenuItem::Submenu("Open with"),
                MenuItem::Row("Cut"),
                MenuItem::Row("Copy"),
                MenuItem::Row("Rename"),
                trash,
                delete,
                MenuItem::Row("Properties"),
            ],
            MenuKind::Empty(grid) => &[
                MenuItem::Row("New folder"),
                paste("Paste"),
                MenuItem::Row("Open in terminal"),
                MenuItem::Row("Bookmark this folder"),
                MenuItem::Row("New window"),
                MenuItem::Toggle("Show hidden files", hidden),
                MenuItem::Row("Keyboard shortcuts"),
                MenuItem::Submenu("Sort by"),
            ][..7 + usize::from(grid)],
            MenuKind::Folder => &[
                MenuItem::Row("Open"),
                MenuItem::Row("Open in terminal"),
                MenuItem::Row("Cut"),
                MenuItem::Row("Copy"),
                paste("Paste into"),
                MenuItem::Row("Rename"),
                trash,
                delete,
                MenuItem::Row("Bookmark"),
                MenuItem::Row("Properties"),
            ],
            MenuKind::Place(empty_trash) => &[
                MenuItem::Row("Open"),
                MenuItem::Row("Open in terminal"),
                MenuItem::Row("Empty Trash"),
            ][..2 + usize::from(empty_trash)],
            MenuKind::Device => &[
                MenuItem::Row("Open"),
                MenuItem::Row("Open in terminal"),
                MenuItem::Row("Properties"),
            ],
            MenuKind::Bookmark(available, _) => {
                super::super::sidebar::bookmarks::menu_items(available)
            }
            MenuKind::Shortcuts => &[
                MenuItem::Row("Edit path     Ctrl+L"),
                MenuItem::Row("Filter     Ctrl+F"),
                MenuItem::Row("Back     Alt+Left"),
                MenuItem::Row("Parent     Alt+Up"),
                MenuItem::Row("Open in terminal     Ctrl+Alt+T"),
                MenuItem::Row("Reload     F5"),
                MenuItem::Row("New window     Ctrl+N"),
                MenuItem::Row("Show hidden files     Ctrl+H"),
                MenuItem::Row("Zoom     Ctrl+= / Ctrl+- / Ctrl+0"),
            ],
            MenuKind::OpenWith => &[],
        };

        items[..values.len()].copy_from_slice(values);
        let mut count = values.len();

        if let Some(item) = self.compress {
            items[count] = item;
            count += 1;
        }

        if self.flash_row.is_some() {
            items[count] = MenuItem::Row("Flash to drive…");
            count += 1;
        }

        (items, count)
    }

    pub fn command(&self, action: MenuAction) -> Option<Command> {
        use super::super::sidebar::bookmarks::{MenuAction as Bookmark, menu_command};

        match (self.kind, action) {
            (_, MenuAction::Activate(index)) if self.flash_row == Some(index) => {
                self.target.clone().map(Command::Flash)
            }

            (MenuKind::Context(..) | MenuKind::Archive(..), MenuAction::Activate(8))
            | (MenuKind::Folder, MenuAction::Activate(10))
                if matches!(self.compress, Some(MenuItem::Row(_))) =>
            {
                self.target.clone().map(Command::Compress)
            }

            (MenuKind::Archive(true, _), MenuAction::Activate(index @ (0 | 1))) => self
                .target
                .clone()
                .map(|path| Command::Extract(path, index == 1)),
            (MenuKind::Archive(..), MenuAction::Activate(index @ 2..=6)) => {
                Some(Command::Operation(
                    [
                        Action::Cut,
                        Action::Copy,
                        Action::Rename,
                        Action::Trash,
                        Action::Delete,
                    ][index - 2],
                ))
            }
            (MenuKind::Bookmark(available, _), MenuAction::Activate(index)) => {
                menu_command(available, index, self.target.clone()?)
            }
            (MenuKind::Folder, MenuAction::Activate(8)) => {
                Some(Command::Bookmark(Bookmark::Add, self.target.clone()?))
            }
            (MenuKind::Empty(_), MenuAction::Activate(3)) => {
                Some(Command::Operation(Action::Bookmark))
            }
            (MenuKind::Empty(_), MenuAction::Activate(4)) => Some(Command::NewWindow),
            (MenuKind::Empty(_), MenuAction::Toggle(5, hidden)) => Some(Command::Hidden(hidden)),
            (MenuKind::Empty(_), MenuAction::Activate(6)) => Some(Command::Shortcuts),
            (MenuKind::Empty(true), MenuAction::Activate(7)) => Some(Command::SortMenu),
            (MenuKind::Sort, MenuAction::Activate(index)) => {
                [Column::Name, Column::Size, Column::Modified, Column::Type]
                    .get(index)
                    .copied()
                    .map(Command::Sort)
            }
            (MenuKind::Context(_, true), MenuAction::Activate(0)) => {
                self.target.clone().map(Command::Run)
            }
            (
                MenuKind::Context(..) | MenuKind::Folder | MenuKind::Place(_) | MenuKind::Device,
                MenuAction::Activate(0),
            ) if let Some(target) = &self.target => Some(Command::Open(target.clone())),

            (MenuKind::Context(..), MenuAction::Activate(1))
            | (MenuKind::Archive(..), MenuAction::Activate(7))
                if self.target.is_some() =>
            {
                self.target.clone().map(Command::OpenWith)
            }

            (MenuKind::Device, MenuAction::Activate(2)) => {
                self.target.clone().map(Command::DeviceProperties)
            }
            (MenuKind::Place(true), MenuAction::Activate(2)) => Some(Command::EmptyTrash),
            (MenuKind::Context(..), MenuAction::Activate(7))
            | (MenuKind::Folder, MenuAction::Activate(9)) => {
                self.target.clone().map(Command::Properties)
            }
            (MenuKind::Context(..) | MenuKind::Empty(_), MenuAction::Activate(index)) => {
                self.context_operation(index)
            }
            (MenuKind::Folder, MenuAction::Activate(4)) if self.paste => {
                self.target.clone().map(Command::PasteInto)
            }
            (MenuKind::Folder, MenuAction::Activate(index @ (2 | 3 | 5..=7))) => {
                let action = match index {
                    2 => Action::Cut,
                    3 => Action::Copy,
                    5 => Action::Rename,
                    6 => Action::Trash,
                    _ => Action::Delete,
                };

                Some(Command::Operation(action))
            }
            (MenuKind::Place(_) | MenuKind::Folder | MenuKind::Device, MenuAction::Activate(1)) => {
                Some(Command::Terminal(self.target.clone()))
            }
            _ => None,
        }
    }

    fn context_operation(&self, index: usize) -> Option<Command> {
        let action = if self.target.is_some() {
            [
                Action::Open,
                Action::Open,
                Action::Cut,
                Action::Copy,
                Action::Rename,
                Action::Trash,
                Action::Delete,
            ]
            .get(index)
            .copied()
        } else {
            [Action::NewFolder, Action::Paste].get(index).copied()
        };

        match action {
            Some(Action::Paste) if !self.paste => None,
            _ => Some(action.map_or(Command::Terminal(None), Command::Operation)),
        }
    }
}
