use std::path::PathBuf;

use files_ops::fileops::{Job, Kind};
use stilra_app::{
    ui::{Brush, Rect, TextEdit, text::Style},
    wl::KeyEvent,
};

use super::{
    super::{bindings, layout::Layout},
    App,
};

pub(super) struct NameEdit {
    path: PathBuf,
    row: Option<usize>,
    edit: TextEdit,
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

        let field = layout.fields(row)[0].inset(3);
        let style = Style::new(13, 500);
        let value = self.edit.value();
        let selection = self.edit.selection();
        let left = brush
            .text
            .measure(&value[..selection.start], style)
            .min(field.width - 12);
        let right = brush
            .text
            .measure(&value[..selection.end], style)
            .min(field.width - 12);
        brush.painter.fill(field, 6, brush.theme.focus);
        brush.painter.fill(field.inset(1), 5, brush.theme.popover);
        brush.painter.fill(
            Rect::new(
                field.x + 6 + left,
                field.y + 4,
                (right - left).max(1),
                field.height - 8,
            ),
            0,
            brush.theme.soft,
        );
        brush.label_left(value, style, field.inset(6), brush.theme.text1);
    }
}

impl App {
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
            edit: TextEdit::new(name, prefix),
        });
        self.operation_damage();
    }

    pub(super) fn begin_folder(&mut self) {
        let name = "New folder".to_owned();
        let prefix = name.len();
        self.ops.name = Some(NameEdit {
            path: self.current().to_owned(),
            row: None,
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
            bindings::ENTER | bindings::TAB | 0xfe20 => {
                self.commit_name(event.sym != bindings::ENTER)
            }
            bindings::BACKSPACE => name.edit.backspace(),
            bindings::LEFT => name.edit.left(),
            bindings::RIGHT => name.edit.right(),
            bindings::HOME => name.edit.home(),
            bindings::END => name.edit.end(),
            97 if event.mods.ctrl() => name.edit.select_all(),
            _ if !event.mods.ctrl() && !event.mods.alt() && !event.mods.logo() => {
                if let Some(character) = event.text.filter(|character| !character.is_control()) {
                    name.edit.insert(character);
                }
            }
            _ => {}
        }

        self.operation_damage();

        true
    }

    fn commit_name(&mut self, advance: bool) {
        let Some(name) = self.ops.name.as_ref() else {
            return;
        };

        let value = name.edit.value();

        if value.is_empty() || value == "." || value == ".." || value.contains('/') {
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
            Some(Job::new(Kind::Folder, vec![name.path.join(value)], None))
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
