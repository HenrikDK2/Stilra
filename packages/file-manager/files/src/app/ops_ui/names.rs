use std::path::PathBuf;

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
        let name = name.to_owned();
        let prefix = name.len();
        self.ops.name = Some(NameEdit {
            path: self.current().to_owned(),
            row: None,
            create: kind,
            edit: TextEdit::new(name, prefix),
        });
        self.operation_damage();
    }

    pub(in super::super) fn dismiss_name(&mut self) {
        if self.ops.name.take().is_some() {
            self.operation_damage();
        }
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

        let row = name.row;

        let job = if row.is_some() {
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
        self.dismiss_name();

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
