use files_core::Column;
use stilra_app::ui::widgets::{MenuAction, MenuItem};

use super::{Action, Command, MenuData, MenuKind};

impl MenuData {
    pub fn command(&self, action: MenuAction) -> Option<Command> {
        use super::super::sidebar::bookmarks::{MenuAction as Bookmark, menu_command};

        match (self.kind, action) {
            (_, MenuAction::Activate(super::rows::ARCHIVE_OPEN)) => {
                self.target.clone().map(Command::Open)
            }
            (_, MenuAction::Activate(super::rows::DEFAULT))
                if let Some(app) = self
                    .choices
                    .as_ref()
                    .and_then(|choices| choices.default.clone()) =>
            {
                self.target.clone().map(|path| Command::Launch(app, path))
            }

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
