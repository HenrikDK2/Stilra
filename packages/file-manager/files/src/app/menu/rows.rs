use files_ops::apps::Choices;
use stilra_app::ui::{
    IconKind,
    widgets::{MenuAction, MenuItem, PopupItem},
};

use super::MenuKind;

pub(in crate::app) const DEFAULT: usize = usize::MAX;
pub(super) const ARCHIVE_OPEN: usize = DEFAULT - 1;

pub(super) struct Declaration<'a> {
    pub kind: MenuKind,
    pub removal: [MenuItem<'static>; 2],
    pub compress: Option<MenuItem<'static>>,
    pub flash: bool,
    pub choices: Option<&'a Choices>,
    pub default_label: &'a str,
    pub paste: bool,
    pub hidden: bool,
}

pub(super) struct Rows<'a> {
    commands: [(usize, PopupItem<'a>); 13],
    count: usize,
    applications: Option<&'a Choices>,
    excluded: Option<usize>,
}

impl<'a> Rows<'a> {
    pub fn len(&self) -> usize {
        self.count
    }

    pub fn at(&self, index: usize) -> (usize, PopupItem<'a>) {
        let Some(choices) = self.applications else {
            return self.commands[index];
        };

        if index + 1 == self.count {
            let mut row = PopupItem::new("Other application…").symbol(IconKind::GridLauncher);
            row.section = index > 0;
            return (DEFAULT, row);
        }

        let index = index + usize::from(self.excluded.is_some_and(|default| index >= default));
        let app = &choices.handlers[index];

        (index, PopupItem::new(&app.name).application(&app.id))
    }
}

pub(super) fn translate(rows: &Rows<'_>, action: MenuAction, hidden: bool) -> MenuAction {
    match action {
        MenuAction::Activate(index) => match rows.at(index) {
            (5, row) if row.label == "Show hidden files" => MenuAction::Toggle(5, !hidden),
            (command, _) => MenuAction::Activate(command),
        },
        action => action,
    }
}

impl<'a> Declaration<'a> {
    pub fn rows(&self) -> Rows<'a> {
        let default = self.choices.and_then(|choices| choices.default.as_ref());
        let mut rows = Rows {
            commands: [(0, PopupItem::new("")); 13],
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
                rows.commands[0] = (DEFAULT, PopupItem::new("Other application…").enabled(false));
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

        if matches!(self.kind, MenuKind::Archive(..)) {
            push(default_row.map_or(
                (ARCHIVE_OPEN, PopupItem::new("Open").symbol(IconKind::File)),
                |row| (DEFAULT, row),
            ));
            push((
                7,
                PopupItem::new("Open With")
                    .symbol(IconKind::GridLauncher)
                    .submenu(),
            ));
        }

        for (index, &item) in items[..count].iter().enumerate() {
            if matches!(self.kind, MenuKind::Archive(..)) && index == 7 {
                continue;
            }

            if matches!(self.kind, MenuKind::Context(_, false))
                && index == 0
                && let Some(row) = default_row
            {
                push((DEFAULT, row));
                continue;
            }

            let row = decorate(item);
            push((index, row));

            if matches!(self.kind, MenuKind::Context(_, true))
                && index == 0
                && let Some(row) = default_row
            {
                push((DEFAULT, row.shortcut("")));
            }
        }

        rows
    }

    pub(super) fn items(&self) -> ([MenuItem<'static>; 11], usize) {
        let blank = MenuItem::Row("");
        let mut items = [blank; 11];

        let paste = if self.paste {
            MenuItem::Row
        } else {
            MenuItem::Disabled
        };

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
                MenuItem::Toggle("Show hidden files", self.hidden),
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
            MenuKind::OpenWith | MenuKind::Applications => &[],
        };

        items[..values.len()].copy_from_slice(values);
        let mut count = values.len();

        if let Some(item) = self.compress {
            items[count] = item;
            count += 1;
        }

        if self.flash {
            items[count] = MenuItem::Row("Flash to drive…");
            count += 1;
        }

        (items, count)
    }
}

fn decorate(item: MenuItem<'static>) -> PopupItem<'static> {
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
    let label = if label == "Open with" {
        "Open With"
    } else {
        label
    };
    let mut row = PopupItem::new(label).enabled(enabled).shortcut(shortcut);

    if submenu {
        row = row.submenu();
    }

    row.section = matches!(
        label,
        "Cut"
            | "Move to Trash"
            | "Properties"
            | "Extract here"
            | "Open in terminal"
            | "Show hidden files"
            | "Compress…"
            | "Empty Trash"
    );
    row.destructive = matches!(
        label,
        "Move to Trash" | "Delete permanently" | "Remove from bookmarks" | "Empty Trash"
    );

    let (icon, shortcut) = match label {
        "Open" => (IconKind::Folder, "Enter"),
        "Open With" => (IconKind::GridLauncher, ""),
        "Run" => (IconKind::Run, "Enter"),
        "Cut" => (IconKind::Cut, "Ctrl+X"),
        "Copy" => (IconKind::Copy, "Ctrl+C"),
        "Paste" | "Paste into" => (IconKind::Clipboard, "Ctrl+V"),
        "Rename" => (IconKind::Edit, "F2"),
        "Move to Trash" => (IconKind::Trash, "Delete"),
        "Empty Trash" => (IconKind::Trash, ""),
        "Delete permanently" | "Remove from bookmarks" => (IconKind::Close, shortcut),
        "Compress…" | "Extract here" | "Extract to folder…" => (IconKind::Archive, ""),
        "Properties" => (IconKind::Properties, "Alt+Enter"),
        "New folder" => (IconKind::NewFolder, "Ctrl+Shift+N"),
        "Open in terminal" => (IconKind::Terminal, "Ctrl+Alt+T"),
        "Bookmark" | "Bookmark this folder" => (IconKind::Bookmark, ""),
        "New window" => (IconKind::NewWindow, "Ctrl+N"),
        "Show hidden files" if checked => (IconKind::Check, "Ctrl+H"),
        "Show hidden files" => return row.shortcut("Ctrl+H"),
        "Keyboard shortcuts" => (IconKind::Keyboard, ""),
        "Sort by" => (IconKind::Sort, ""),
        "Flash to drive…" => (IconKind::Drive, ""),
        _ => return row,
    };

    row.symbol(icon).shortcut(shortcut)
}
