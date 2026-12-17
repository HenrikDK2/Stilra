use std::{ffi::OsString, path::PathBuf};

use files_core::{Entries, EntryId, Sort};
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

pub(super) struct NameEdit {
    path: PathBuf,
    row: Option<usize>,
    /// Stand-in entry that holds the new item's sorted place while its name is edited.
    placeholder: Option<EntryId>,
    /// `Rename` for an existing row, otherwise the item kind to create.
    create: Kind,
    pub(super) edit: TextEdit,
}

impl NameEdit {
    pub fn paint(&self, brush: &mut Brush, layout: Layout, scroll: i32) {
        let row = layout.list.cell(
            self.row.unwrap_or(0),
            if self.row.is_some() { scroll } else { 0 },
        );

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

        Some((name.row?, &name.edit))
    }

    /// Wrapped line count of the open name editor at a caption label width.
    pub(in crate::app) fn renaming_lines(&mut self, width: i32) -> Option<usize> {
        let scale = self.window.target.scale();
        let name = self.ops.name.as_ref()?;

        Some(name.edit.wrapped_lines(&mut self.text, width, scale))
    }

    pub(super) fn begin_rename(&mut self) {
        let Some(row) = self.list.cursor else {
            return;
        };

        let Some((path, _)) = self.row_path(row) else {
            return;
        };

        if self.selected_paths().as_slice() != [path.as_path()] {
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
        self.ops.name = Some(NameEdit {
            path,
            row: Some(row),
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
        let (placeholder, row) =
            match place_new(&mut self.list.entries, &name, entry_kind, sort, hidden) {
                Some((id, row)) => (Some(id), Some(row)),
                None => (None, None),
            };
        self.ops.name = Some(NameEdit {
            path: self.current().to_owned(),
            row,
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
            bindings::ENTER | bindings::TAB | bindings::ISO_LEFT_TAB => {
                self.commit_name(event.sym != bindings::ENTER)
            }
            _ if wrapped_motion(&mut name.edit, &mut self.text, event) => {}
            _ => {
                stilra_app::text_field::key(&mut name.edit, event);
            }
        }

        self.operation_damage();

        true
    }

    fn commit_name(&mut self, advance: bool) {
        let Some(name) = self.ops.name.as_ref() else {
            return;
        };

        let value = name.edit.value();

        if !is_single_component(value.as_ref()) {
            self.report("Enter a single file or folder name".into());
            return;
        }

        let renaming = name.create == Kind::Rename;
        let row = name.row.filter(|_| renaming);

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

        if advance
            && let Some(next) = row.map(|row| row + 1)
            && let Some((path, _)) = self.row_path(next)
        {
            self.list.choose(next, self.layout, false, false);
            self.rename_row(next, path);
        }
    }
}

/// Adds a stand-in for a new item and returns it with its row in the sorted, visible listing.
/// The editor opens at that row; the real entry arrives from the directory watch after the
/// stand-in is removed, and takes its place under the current sort.
fn place_new(
    entries: &mut Entries,
    name: &str,
    kind: files_core::Kind,
    sort: Sort,
    hidden: bool,
) -> Option<(EntryId, usize)> {
    let id = entries.push(name.as_ref(), kind)?;
    entries.view(sort, hidden, "");

    let row = entries.visible().iter().position(|&entry| entry == id);

    entries.clear_selection();

    match row {
        Some(row) => {
            entries.select(id, false);
            Some((id, row))
        }
        None => {
            entries.remove(id);
            entries.view(sort, hidden, "");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use files_core::Kind;

    fn listing() -> Entries {
        let mut entries = Entries::default();
        for (name, kind) in [
            ("alpha", Kind::Directory),
            ("zeta", Kind::Directory),
            ("apple.txt", Kind::File),
            ("zebra.txt", Kind::File),
        ] {
            entries.push(name.as_ref(), kind).unwrap();
        }
        entries.view(Sort::default(), false, "");
        entries
    }

    fn names(entries: &Entries) -> Vec<String> {
        entries
            .visible()
            .iter()
            .map(|&id| entries.name(id).unwrap().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn new_folder_takes_its_sorted_place_among_folders_not_the_top() {
        let mut entries = listing();
        let (id, row) = place_new(
            &mut entries,
            "New folder",
            Kind::Directory,
            Sort::default(),
            false,
        )
        .unwrap();

        assert_eq!(row, 1, "{:?}", names(&entries));
        assert_eq!(entries.visible()[row], id);
        assert!(entries.selection().eq([id]));
    }

    #[test]
    fn new_file_goes_after_the_folders_at_its_name_order() {
        let mut entries = listing();
        let (id, row) =
            place_new(&mut entries, "New file", Kind::File, Sort::default(), false).unwrap();

        assert_eq!(row, 3, "{:?}", names(&entries));
        assert_eq!(entries.visible()[row], id);
    }

    #[test]
    fn removing_the_stand_in_restores_the_listing() {
        let mut entries = listing();
        let before = names(&entries);
        let (id, _) = place_new(
            &mut entries,
            "New folder",
            Kind::Directory,
            Sort::default(),
            false,
        )
        .unwrap();
        entries.remove(id);
        entries.view(Sort::default(), false, "");

        assert_eq!(names(&entries), before);
    }

    #[test]
    fn new_name_is_real_text_selected_whole_with_the_caret_at_its_end() {
        let edit = TextEdit::new("New folder".to_owned(), "New folder".len());

        assert_eq!(edit.value(), "New folder");
        assert_eq!(edit.selection(), 0.."New folder".len());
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
