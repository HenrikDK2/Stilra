use files_core::Column;
use files_ops::apps::Choices;
use stilra_app::ui::{
    IconKind,
    widgets::{MenuItem, PopupItem},
};

use super::{MenuKind, commands::Choice};

const SHORTCUT_ROWS: [(Choice<'static>, MenuItem<'static>); 9] = [
    (Choice::None, MenuItem::Row("Edit path     Ctrl+L")),
    (Choice::None, MenuItem::Row("Filter     Ctrl+F")),
    (Choice::None, MenuItem::Row("Back     Alt+Left")),
    (Choice::None, MenuItem::Row("Parent     Alt+Up")),
    (
        Choice::HelpTerminal,
        MenuItem::Row("Open in terminal     Ctrl+Alt+T"),
    ),
    (Choice::None, MenuItem::Row("Reload     F5")),
    (Choice::None, MenuItem::Row("New window     Ctrl+N")),
    (Choice::None, MenuItem::Row("Show hidden files     Ctrl+H")),
    (
        Choice::None,
        MenuItem::Row("Zoom     Ctrl+= / Ctrl+- / Ctrl+0"),
    ),
];

pub(super) struct Declaration<'a> {
    pub kind: MenuKind,
    pub removal: [MenuItem<'static>; 2],
    pub compress: Option<bool>,
    pub flash: bool,
    pub choices: Option<&'a Choices>,
    pub default_label: &'a str,
    pub paste: bool,
    pub hidden: bool,
}

pub(super) struct Rows<'a> {
    commands: [(Choice<'a>, PopupItem<'a>); 13],
    count: usize,
    applications: Option<&'a Choices>,
    excluded: Option<usize>,
}

impl<'a> Rows<'a> {
    pub fn len(&self) -> usize {
        self.count
    }

    pub fn at(&self, index: usize) -> (Choice<'a>, PopupItem<'a>) {
        let Some(choices) = self.applications else {
            return self.commands[index];
        };

        if index + 1 == self.count {
            let mut row = PopupItem::new("Other application…").symbol(IconKind::GridLauncher);
            row.section = index > 0;
            return (Choice::OtherApplication, row);
        }

        let index = index + usize::from(self.excluded.is_some_and(|default| index >= default));
        let app = &choices.handlers[index];

        (
            Choice::Application(&app.id),
            PopupItem::new(&app.name).application(&app.id),
        )
    }
}

impl<'a> Declaration<'a> {
    pub fn rows(&self) -> Rows<'a> {
        let default = self.choices.and_then(|choices| choices.default.as_ref());
        let mut rows = Rows {
            commands: [(Choice::None, PopupItem::new("")); 13],
            count: 0,
            applications: None,
            excluded: None,
        };

        if matches!(self.kind, MenuKind::Applications) {
            if let Some(choices) = self.choices {
                rows.applications = Some(choices);
                rows.excluded = default.and_then(|default| {
                    choices.handlers.iter().position(|app| app.id == default.id)
                });
                rows.count = choices.handlers.len() + 1 - usize::from(rows.excluded.is_some());
            } else {
                rows.commands[0] = (
                    Choice::OtherApplication,
                    PopupItem::new("Other application…").enabled(false),
                );
                rows.count = 1;
            }

            return rows;
        }

        let (items, count) = self.items();
        let mut push = |row| {
            rows.commands[rows.count] = row;
            rows.count += 1;
        };

        let default_row = default.map(|app| {
            PopupItem::new(self.default_label)
                .application(&app.id)
                .shortcut("Enter")
        });

        if matches!(self.kind, MenuKind::Archive { .. }) {
            push(default_row.map_or(
                (Choice::Open, PopupItem::new("Open").symbol(IconKind::File)),
                |row| (Choice::DefaultApplication, row),
            ));
            let (choice, item) = Choice::OpenWith.submenu();
            push((choice, choice.decorate(item)));
        }

        for &(choice, item) in &items[..count] {
            if matches!(self.kind, MenuKind::Archive { .. }) && choice == Choice::OpenWith {
                continue;
            }

            if matches!(
                self.kind,
                MenuKind::Context {
                    runnable: false,
                    ..
                }
            ) && matches!(choice, Choice::Open | Choice::Run)
                && let Some(row) = default_row
            {
                push((Choice::DefaultApplication, row));
                continue;
            }

            let row = choice.decorate(item);
            push((choice, row));

            if matches!(self.kind, MenuKind::Context { runnable: true, .. })
                && matches!(choice, Choice::Open | Choice::Run)
                && let Some(row) = default_row
            {
                push((Choice::DefaultApplication, row.shortcut("")));
            }
        }

        rows
    }

    pub(super) fn items(&self) -> ([(Choice<'static>, MenuItem<'static>); 11], usize) {
        let blank = (Choice::None, MenuItem::Row(""));
        let mut items = [blank; 11];

        let [trash, delete] = self.removal;
        let extract = matches!(
            self.kind,
            MenuKind::Archive {
                extract_enabled: true,
                ..
            }
        );

        let primary = if matches!(self.kind, MenuKind::Context { runnable: true, .. }) {
            Choice::Run
        } else {
            Choice::Open
        };

        let values: &[(Choice<'static>, MenuItem<'static>)] = match self.kind {
            MenuKind::Archive { .. } => &[
                Choice::ExtractHere.enabled_row(extract),
                Choice::ExtractFolder.enabled_row(extract),
                Choice::Cut.row(),
                Choice::Copy.row(),
                Choice::Rename.row(),
                (Choice::Trash, trash),
                (Choice::Delete, delete),
                Choice::OpenWith.submenu(),
            ],
            MenuKind::Sort => &[
                Choice::Sort(Column::Name).row(),
                Choice::Sort(Column::Size).row(),
                Choice::Sort(Column::Modified).row(),
                Choice::Sort(Column::Type).row(),
            ],
            MenuKind::Context { .. } => &[
                primary.row(),
                Choice::OpenWith.submenu(),
                Choice::Cut.row(),
                Choice::Copy.row(),
                Choice::Rename.row(),
                (Choice::Trash, trash),
                (Choice::Delete, delete),
                Choice::Properties.row(),
            ],
            MenuKind::Empty { show_sort } => &[
                Choice::NewFolder.row(),
                Choice::Paste.enabled_row(self.paste),
                Choice::Terminal.row(),
                Choice::BookmarkCurrent.row(),
                Choice::NewWindow.row(),
                (
                    Choice::Hidden,
                    MenuItem::Toggle(Choice::Hidden.label(), self.hidden),
                ),
                Choice::Shortcuts.row(),
                Choice::SortMenu.submenu(),
            ][..7 + usize::from(show_sort)],
            MenuKind::Folder => &[
                Choice::Open.row(),
                Choice::Terminal.row(),
                Choice::Cut.row(),
                Choice::Copy.row(),
                Choice::PasteInto.enabled_row(self.paste),
                Choice::Rename.row(),
                (Choice::Trash, trash),
                (Choice::Delete, delete),
                Choice::Bookmark.row(),
                Choice::Properties.row(),
            ],
            MenuKind::Place { empty_trash } => &[
                Choice::Open.row(),
                Choice::Terminal.row(),
                Choice::EmptyTrash.row(),
            ][..2 + usize::from(empty_trash)],
            MenuKind::Device => &[
                Choice::Open.row(),
                Choice::Terminal.row(),
                Choice::DeviceProperties.row(),
            ],
            MenuKind::Bookmark { available, .. } => &[
                Choice::Open.row(),
                Choice::Terminal.row(),
                Choice::RenameBookmark.row(),
                Choice::RemoveBookmark.row(),
            ][if available { 0 } else { 2 }..],
            MenuKind::Shortcuts => &SHORTCUT_ROWS,
            MenuKind::OpenWith | MenuKind::Applications => &[],
        };

        items[..values.len()].copy_from_slice(values);
        let mut count = values.len();

        if let Some(item) = self.compress {
            items[count] = Choice::Compress.enabled_row(item);
            count += 1;
        }

        if self.flash {
            items[count] = Choice::Flash.row();
            count += 1;
        }

        (items, count)
    }
}
