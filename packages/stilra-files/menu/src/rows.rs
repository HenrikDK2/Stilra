use files_core::Column;
use files_ops::apps::Choices;
use stilra_app::ui::{
    IconKind,
    widgets::{MenuItem, MenuRows, PopupItem},
};

use super::{MenuKind, commands::Choice};

mod selection;

pub struct Declaration<'a> {
    pub kind: MenuKind,
    pub removal: [MenuItem<'static>; 2],
    pub hints: &'a super::hints::Hints,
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

pub struct Rows<'a> {
    commands: [(Choice<'a>, PopupItem<'a>); 17],
    overflow: Vec<(Choice<'a>, PopupItem<'a>)>,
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

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn at(&self, index: usize) -> (Choice<'a>, PopupItem<'a>) {
        let Some(choices) = self.applications else {
            return self
                .commands
                .get(index)
                .copied()
                .unwrap_or_else(|| self.overflow[index - self.commands.len()]);
        };

        if self.other && index + 1 == self.count {
            let mut row = PopupItem::new("Other application").symbol(IconKind::GridLauncher);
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
    pub fn editor_count(&self) -> usize {
        self.choices.map_or(0, |choices| choices.editors.len())
    }

    pub fn rows(&self) -> Rows<'a> {
        let default = self.choices.and_then(|choices| choices.default.as_ref());
        let mut rows = Rows {
            commands: [(Choice::None, PopupItem::new("")); 17],
            overflow: Vec::new(),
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
                    PopupItem::new("Other application").enabled(false),
                );
                rows.count = 1;
            }

            return rows;
        }

        let (items, count) = self.items();
        let mut push = |row| {
            if let Some(slot) = rows.commands.get_mut(rows.count) {
                *slot = row;
            } else {
                rows.overflow.push(row);
            }

            rows.count += 1;
        };

        let default_row = default.map(|app| {
            PopupItem::new(self.default_label)
                .application(&app.id)
                .shortcut(self.hints.get(Choice::DefaultApplication))
        });

        let shifted = self.layout.is_none()
            && self.kind.shift() == Some(true)
            && matches!(self.removal[0], MenuItem::Row(_));

        for (choice, item) in self.arranged(&items[..count]) {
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

            let mut row = if choice == Choice::Edit {
                let row = PopupItem::new(self.editor_label).symbol(IconKind::Edit);

                if self.editor_count() > 1 {
                    row.submenu()
                } else {
                    row
                }
            } else if let Choice::Custom(index) = choice {
                PopupItem::new(&self.actions[index].label).symbol(IconKind::Run)
            } else {
                choice.decorate(item, self.hints)
            };
            if let Some(section) = self.selection_section(choice) {
                row.section = section;
            }
            if shifted && matches!(choice, Choice::Delete | Choice::ExtractTrash) {
                row = row.shifted(true);
            }
            push((choice, row));

            if self.default_after(choice)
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

    pub fn items(&self) -> ([(Choice<'static>, MenuItem<'static>); 16], usize) {
        let mut items = [(Choice::None, MenuItem::Row("")); 16];

        let values: &[(Choice<'static>, MenuItem<'static>)] = match self.kind {
            MenuKind::Folder { shift, .. }
            | MenuKind::Archive { shift, .. }
            | MenuKind::Context { shift, .. } => return self.selection_items(shift),
            MenuKind::Sort => &[
                Choice::Sort(Column::Name).row(),
                Choice::Sort(Column::Size).row(),
                Choice::Sort(Column::Modified).row(),
                Choice::Sort(Column::Type).row(),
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
            MenuKind::Place { empty_trash } => &[
                Choice::Open.row(),
                Choice::Terminal.row(),
                Choice::EmptyTrash.row(),
            ][..2 + usize::from(empty_trash)],
            MenuKind::LocalShare => &[
                Choice::Open.row(),
                Choice::Terminal.row(),
                (Choice::Share, MenuItem::Row("Manage sharing")),
            ],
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
        (items, values.len())
    }

    /// Applies the configured order and visibility to the rows a menu offers.
    /// Open in editor shows when an editor is installed: by default everywhere but archives,
    /// and in a configured list wherever it is named.
    fn arranged<'b>(
        &'b self,
        items: &'b [(Choice<'static>, MenuItem<'static>)],
    ) -> impl Iterator<Item = (Choice<'static>, MenuItem<'static>)> + 'b {
        let custom = self.layout.into_iter().flatten().filter_map(|&wanted| {
            if matches!(wanted, Choice::Custom(_)) {
                return Some((wanted, MenuItem::Row("")));
            }

            items.iter().copied().find(|(choice, _)| {
                super::layout::same(*choice, wanted)
                    && (*choice != Choice::Edit || self.editor_count() > 0)
            })
        });
        let editor_default =
            self.editor_count() > 0 && !matches!(self.kind, MenuKind::Archive { .. });
        let defaults = items.iter().copied().filter(move |(choice, _)| {
            self.layout.is_none() && (*choice != Choice::Edit || editor_default)
        });
        custom.chain(defaults)
    }
}

#[cfg(test)]
mod tests;
