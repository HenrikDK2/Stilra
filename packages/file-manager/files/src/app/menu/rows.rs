use files_core::Column;
use files_ops::apps::Choices;
use stilra_app::ui::{
    IconKind,
    widgets::{MenuItem, MenuRows, PopupItem},
};

use super::{MenuKind, commands::Choice};

pub(super) struct Declaration<'a> {
    pub kind: MenuKind,
    pub removal: [MenuItem<'static>; 2],
    pub compress: Option<bool>,
    pub flash: bool,
    pub layout: Option<&'a [Choice<'static>]>,
    pub actions: &'a [super::Custom],
    pub choices: Option<&'a Choices>,
    pub default_label: &'a str,
    pub editor_label: &'a str,
    pub paste: bool,
    pub hidden: bool,
}

pub(super) struct Rows<'a> {
    commands: [(Choice<'a>, PopupItem<'a>); 17],
    count: usize,
    applications: Option<&'a Choices>,
    excluded: Option<usize>,
    other: bool,
}

impl MenuRows for Rows<'_> {
    fn count(&self, _page: usize) -> usize {
        self.len()
    }

    fn item(&self, _page: usize, row: usize) -> PopupItem<'_> {
        self.at(row).1
    }
}

impl<'a> Rows<'a> {
    pub fn len(&self) -> usize {
        self.count
    }

    pub fn at(&self, index: usize) -> (Choice<'a>, PopupItem<'a>) {
        let Some(choices) = self.applications else {
            return self.commands[index];
        };

        if self.other && index + 1 == self.count {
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
    /// Installed editors found for the item; zero hides Open in editor.
    pub(super) fn editor_count(&self) -> usize {
        self.choices.map_or(0, |choices| choices.editors.len())
    }

    pub fn rows(&self) -> Rows<'a> {
        let default = self.choices.and_then(|choices| choices.default.as_ref());
        let mut rows = Rows {
            commands: [(Choice::None, PopupItem::new("")); 17],
            count: 0,
            applications: None,
            excluded: None,
            other: matches!(self.kind, MenuKind::Applications),
        };

        if matches!(self.kind, MenuKind::Applications | MenuKind::Editors) {
            if let Some(choices) = self.choices {
                rows.applications = Some(choices);
                rows.excluded = default.and_then(|default| {
                    choices.handlers.iter().position(|app| app.id == default.id)
                });
                rows.count = choices.handlers.len() + usize::from(rows.other)
                    - usize::from(rows.excluded.is_some());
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

        for &(choice, item) in &items[..count] {
            let archive = matches!(self.kind, MenuKind::Archive { .. });

            if (archive
                || matches!(
                    self.kind,
                    MenuKind::Context {
                        runnable: false,
                        ..
                    }
                ))
                && matches!(choice, Choice::Open | Choice::Run)
            {
                if let Some(row) = default_row {
                    push((Choice::DefaultApplication, row));
                    continue;
                } else if archive {
                    push((choice, PopupItem::new("Open").symbol(IconKind::File)));
                    continue;
                }
            }

            let row = if choice == Choice::Edit {
                let row = PopupItem::new(self.editor_label).symbol(IconKind::Edit);

                if self.editor_count() > 1 {
                    row.submenu()
                } else {
                    row
                }
            } else if let Choice::Custom(index) = choice {
                PopupItem::new(&self.actions[index].label).symbol(IconKind::Run)
            } else {
                choice.decorate(item)
            };
            push((choice, row));

            if matches!(self.kind, MenuKind::Context { runnable: true, .. })
                && matches!(choice, Choice::Open | Choice::Run)
                && let Some(row) = default_row
            {
                push((Choice::DefaultApplication, row.shortcut("")));
            }
        }

        if rows.count > 0 {
            rows.commands[0].1.section = false;
        }

        rows
    }

    pub(super) fn items(&self) -> ([(Choice<'static>, MenuItem<'static>); 16], usize) {
        let mut items = [(Choice::None, MenuItem::Row("")); 16];

        let [trash, delete] = self.removal;
        let extract = matches!(
            self.kind,
            MenuKind::Archive {
                source: Some(_),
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
                Choice::Open.row(),
                Choice::OpenWith.submenu(),
                Choice::ExtractHere.enabled_row(extract),
                Choice::ExtractTrash.enabled_row(extract && matches!(trash, MenuItem::Row(_))),
                Choice::Cut.row(),
                Choice::Copy.row(),
                Choice::Rename.row(),
                (Choice::Trash, trash),
                (Choice::Delete, delete),
                Choice::Edit.row(),
                Choice::Properties.row(),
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
                Choice::Edit.row(),
                Choice::Cut.row(),
                Choice::Copy.row(),
                Choice::Rename.row(),
                (Choice::Trash, trash),
                (Choice::Delete, delete),
                Choice::Properties.row(),
            ],
            MenuKind::Empty { show_sort } => &[
                Choice::NewFolder.row(),
                Choice::NewFile.row(),
                Choice::Paste.enabled_row(self.paste),
                Choice::Terminal.row(),
                Choice::Edit.row(),
                Choice::BookmarkCurrent.row(),
                Choice::NewWindow.row(),
                (
                    Choice::Hidden,
                    MenuItem::Toggle(Choice::Hidden.label(), self.hidden),
                ),
                Choice::SortMenu.submenu(),
            ][..8 + usize::from(show_sort)],
            // Folders are bookmarked by dragging them into the sidebar, not from here.
            MenuKind::Folder => &[
                Choice::Open.row(),
                Choice::Terminal.row(),
                Choice::Edit.row(),
                Choice::Cut.row(),
                Choice::Copy.row(),
                Choice::PasteInto.enabled_row(self.paste),
                Choice::Rename.row(),
                (Choice::Trash, trash),
                (Choice::Delete, delete),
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
            MenuKind::OpenWith | MenuKind::Applications | MenuKind::Editors => &[],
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

        self.arrange(items, count)
    }

    /// Applies the configured order and visibility to the rows a menu offers.
    /// Open in editor shows when an editor is installed: by default everywhere but archives,
    /// and in a configured list wherever it is named.
    fn arrange(
        &self,
        mut items: [(Choice<'static>, MenuItem<'static>); 16],
        count: usize,
    ) -> ([(Choice<'static>, MenuItem<'static>); 16], usize) {
        let Some(layout) = self.layout else {
            let editor_default =
                self.editor_count() > 0 && !matches!(self.kind, MenuKind::Archive { .. });
            let mut kept = 0;

            for index in 0..count {
                if items[index].0 != Choice::Edit || editor_default {
                    items[kept] = items[index];
                    kept += 1;
                }
            }

            return (items, kept);
        };

        let pool = items;
        let mut shown = 0;

        for &wanted in layout {
            if shown == items.len() {
                break;
            }

            if matches!(wanted, Choice::Custom(_)) {
                items[shown] = (wanted, MenuItem::Row(""));
                shown += 1;
            } else if let Some(&row) = pool[..count].iter().find(|(choice, _)| {
                super::layout::same(*choice, wanted)
                    && (*choice != Choice::Edit || self.editor_count() > 0)
            }) {
                items[shown] = row;
                shown += 1;
            }
        }

        (items, shown)
    }
}

#[cfg(test)]
mod tests;
