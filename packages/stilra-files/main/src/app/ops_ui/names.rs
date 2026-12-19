use std::{ffi::OsString, path::PathBuf};

use files_core::EntryId;
use files_ops::fileops::{Job, Kind};
use stilra_app::{
    keymap,
    ui::{
        Brush, Text, TextEdit,
        text::Style,
        widgets::{GridView, TextField},
    },
    wl::KeyEvent,
};
use stilra_os::filename::is_single_component;

use super::{
    super::{bindings, layout::Layout},
    App,
};

mod place;

use place::place_new;

pub(super) struct NameEdit {
    path: PathBuf,
    /// Live entry being renamed or created so row index stays valid across reloads/sorts.
    target: Option<EntryId>,
    /// Stand-in entry that holds the new item's sorted place while its name is edited.
    placeholder: Option<EntryId>,
    /// `Rename` for an existing row, otherwise the item kind to create.
    create: Kind,
    pub(super) edit: TextEdit,
}

impl NameEdit {
    pub(super) fn row(&self, entries: &files_core::Entries) -> Option<usize> {
        let id = self.target?;
        entries.visible().iter().position(|&entry| entry == id)
    }

    pub fn paint(&self, brush: &mut Brush, layout: Layout, scroll: i32, row: Option<usize>) {
        let row = layout
            .list
            .cell(row.unwrap_or(0), if row.is_some() { scroll } else { 0 });

        if !row.intersects(layout.list.area()) || !row.intersects(brush.painter.clip()) {
            return;
        }

        if layout.columns.height == 0 {
            let clip = brush.painter.clip();
            brush
                .painter
                .set_clip(clip.intersection(layout.list.area()));
            self.edit
                .paint_wrapped(brush, GridView::label_area(row), true);
            brush.painter.set_clip(clip);
            return;
        }

        TextField::new(layout.name_edit(row))
            .style(Style::new(13, 500))
            .paint(brush, &self.edit, true);
    }
}

/// Up, Down, Home and End move between the wrapped lines of a grid caption edit.
fn wrapped_motion(edit: &mut TextEdit, text: &mut Text, event: KeyEvent) -> bool {
    if event.mods.alt() || event.mods.logo() || event.mods.ctrl() {
        return false;
    }

    let extend = event.mods.shift();

    match event.sym {
        keymap::UP => edit.move_vertical(text, false, extend),
        keymap::DOWN => edit.move_vertical(text, true, extend),
        keymap::HOME => edit.move_line_edge(text, false, extend),
        keymap::END => edit.move_line_edge(text, true, extend),
        _ => false,
    }
}

impl App {
    /// The row being renamed and its editor, while one is open.
    pub(in crate::app) fn renaming(&self) -> Option<(usize, &TextEdit)> {
        let name = self.ops.name.as_ref()?;

        Some((name.row(&self.list.entries)?, &name.edit))
    }

    /// Wrapped line count of the open name editor at a caption label width.
    pub(in crate::app) fn renaming_lines(&mut self, width: i32) -> Option<usize> {
        let scale = self.window.target.scale();
        let name = self.ops.name.as_ref()?;

        Some(name.edit.wrapped_lines(&mut self.text, width, scale))
    }

    pub(in crate::app) fn selected_at_most_one(&self) -> bool {
        if self.input.sidebar_focused {
            return true;
        }
        let entries = &self.list.entries;
        entries
            .visible()
            .iter()
            .copied()
            .filter(|&id| entries.selected(id) && entries.name(id).is_some())
            .take(2)
            .count()
            <= 1
    }

    pub(super) fn selected_single_matches(&self, expected: &std::path::Path) -> bool {
        if self.input.sidebar_focused {
            return false;
        }
        let entries = &self.list.entries;
        let mut selected = entries
            .visible()
            .iter()
            .copied()
            .filter(|&id| entries.selected(id))
            .filter_map(|id| entries.name(id));
        let Some(first) = selected.next() else {
            return false;
        };
        selected.next().is_none() && self.current().join(first) == expected
    }

    pub(super) fn begin_rename(&mut self) {
        let Some(row) = self.list.cursor else {
            return;
        };

        let Some((path, _)) = self.row_path(row) else {
            return;
        };

        if !self.selected_single_matches(&path) {
            return;
        }

        self.rename_row(row, path);
    }

    fn rename_row(&mut self, row: usize, path: PathBuf) {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let prefix = path.file_stem().unwrap_or_default().to_string_lossy().len();
        let target = self.list.entries.visible().get(row).copied();
        self.ops.name = Some(NameEdit {
            path,
            target,
            placeholder: None,
            create: Kind::Rename,
            edit: TextEdit::new(name, prefix),
        });
        self.operation_damage();
    }

    pub(super) fn begin_folder(&mut self) {
        self.begin_create(Kind::Folder, "New folder");
    }

    pub(super) fn begin_file(&mut self) {
        self.begin_create(Kind::File, "New file");
    }

    fn begin_create(&mut self, kind: Kind, name: &str) {
        self.dismiss_name();
        let name = name.to_owned();
        let prefix = name.len();
        let entry_kind = if kind == Kind::Folder {
            files_core::Kind::Directory
        } else {
            files_core::Kind::File
        };
        let sort = self.settings.sort;
        let hidden = self.settings.hidden;
        let filter = self.filter.query.as_ref().map_or("", TextEdit::value);
        let folders_only = self
            .picker
            .as_ref()
            .is_some_and(|picker| picker.mode().directories_only());
        let (placeholder, row) = match place_new(
            &mut self.list.entries,
            &name,
            entry_kind,
            sort,
            (hidden, filter, folders_only),
        ) {
            Some((id, row)) => (Some(id), Some(row)),
            None => (None, None),
        };
        self.ops.name = Some(NameEdit {
            path: self.current().to_owned(),
            target: placeholder,
            placeholder,
            create: kind,
            edit: TextEdit::new(name, prefix),
        });

        if let Some(row) = row {
            self.list.choose(row, self.layout, false, false);
        }

        self.operation_damage();
    }

    pub(in super::super) fn dismiss_name(&mut self) {
        let Some(name) = self.ops.name.take() else {
            return;
        };

        if let Some(id) = name.placeholder {
            let focus = crate::app::filter::Focus::capture(&self.list);
            self.list.entries.remove(id);
            self.list.entries.clear_selection();
            self.apply_filter_preserving(focus);
        }

        self.operation_damage();
    }

    pub(super) fn name_key(&mut self, event: KeyEvent) -> bool {
        let Some(name) = self.ops.name.as_mut() else {
            return false;
        };

        match event.sym {
            bindings::ESC => self.dismiss_name(),
            bindings::ENTER => self.commit_name(0),
            sym if event.mods.reverse_tab(sym) => self.commit_name(-1),
            bindings::TAB => self.commit_name(1),
            _ if wrapped_motion(&mut name.edit, &mut self.text, event) => {}
            _ => {
                stilra_app::text_field::key(&mut name.edit, event);
            }
        }

        self.operation_damage();

        true
    }

    fn commit_name(&mut self, step: isize) {
        let Some(name) = self.ops.name.as_ref() else {
            return;
        };

        let value = name.edit.value();

        if !is_single_component(value.as_ref()) {
            self.report("Enter a single file or folder name".into());
            return;
        }

        let renaming = name.create == Kind::Rename;
        let row = name.row(&self.list.entries).filter(|_| renaming);

        let job = if renaming {
            (name
                .path
                .file_name()
                .map(|name| name.to_string_lossy())
                .as_deref()
                != Some(value))
            .then(|| {
                Job::new(
                    Kind::Rename,
                    vec![name.path.clone()],
                    Some(name.path.with_file_name(value)),
                )
            })
        } else {
            Some(Job::new(name.create, vec![name.path.join(value)], None))
        };
        let created = (!renaming).then(|| OsString::from(value));
        self.dismiss_name();
        self.ops.created = created;

        if let Some(job) = job {
            self.enqueue(job);
        }

        if step != 0
            && let Some(next) = row.and_then(|row| row.checked_add_signed(step))
            && let Some((path, _)) = self.row_path(next)
        {
            self.list.choose(next, self.layout, false, false);
            self.rename_row(next, path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_name_is_real_text_selected_whole_with_the_caret_at_its_end() {
        let edit = TextEdit::new("New folder".to_owned(), "New folder".len());

        assert_eq!(edit.value(), "New folder");
        assert_eq!(edit.selection(), 0.."New folder".len());
    }

    #[test]
    fn name_edit_row_tracks_entry_across_reorders() {
        let mut entries = files_core::Entries::default();
        let alpha = entries
            .push("alpha".as_ref(), files_core::Kind::File)
            .unwrap();
        let zebra = entries
            .push("zebra".as_ref(), files_core::Kind::File)
            .unwrap();
        entries.view(files_core::Sort::default(), false, "");

        let edit = NameEdit {
            path: PathBuf::from("/tmp/zebra"),
            target: Some(zebra),
            placeholder: None,
            create: Kind::Rename,
            edit: TextEdit::new("zebra".into(), 5),
        };
        assert_eq!(edit.row(&entries), Some(1));

        let mut descending = files_core::Sort::default();
        descending.descending = true;
        entries.view(descending, false, "");
        assert_eq!(entries.visible(), &[zebra, alpha]);
        assert_eq!(edit.row(&entries), Some(0));
    }

    #[test]
    fn list_edit_box_starts_after_the_icon_so_it_never_covers_it() {
        use crate::app::grid::Grid;
        use stilra_app::{Size, ui::Rect};

        let layout = Layout::initial(
            Size {
                width: 900,
                height: 600,
            },
            200,
            Grid::default(),
            None,
            None,
        );
        let row = layout.list.cell(0, 0);
        let name = layout.fields(row)[0];
        let edit = layout.name_edit(row);
        let icon = Rect::new(
            name.x + stilra_app::ui::widgets::ITEM_ICON_INSET,
            name.y,
            layout.list_icon_size + 4,
            name.height,
        );

        assert!(edit.x >= icon.right(), "{edit:?} covers {icon:?}");
        assert!(edit.right() <= name.right());
    }
}
