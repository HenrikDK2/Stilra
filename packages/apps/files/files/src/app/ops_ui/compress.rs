use std::{ffi::OsStr, path::PathBuf, sync::atomic::Ordering};

use files_ops::compress::{ArchiveFormat, Compression, valid_name};
use stilra_app::{
    ui::{Brush, Rect, TextEdit, interact::State, text::Style, widgets::Button},
    wl::KeyEvent,
};

use super::{
    super::{bindings, layout::Layout},
    Active, App, Operations,
};

pub(super) fn archive_pill(active: &Active) -> String {
    let progress = &active.progress;
    let count = progress.archive_done.load(Ordering::Relaxed);

    if active.label == "extract" {
        return format!("Extracting · {count} entries");
    }

    let total = progress.archive_total.load(Ordering::Relaxed);
    let bytes = progress.bytes.load(Ordering::Relaxed);
    let percent = bytes.saturating_mul(100).checked_div(total);

    match percent {
        Some(percent) => format!("Compressing · {}%", percent.min(100)),
        None => format!("Compressing · {count} entries"),
    }
}

pub(super) struct CompressEdit {
    sources: Vec<PathBuf>,
    parent: PathBuf,
    name: TextEdit,
    format: ArchiveFormat,
    picking_format: bool,
    invalid: bool,
}

impl App {
    pub(in crate::app) fn begin_compress(&mut self, target: PathBuf) {
        if !self.archiver_available() {
            self.report("Install libarchive (bsdtar)".into());
            return;
        }

        let mut sources = self.selected_paths();

        if !sources.contains(&target) {
            sources = vec![target];
        }

        let parent = self.current().to_owned();

        let template = if sources.len() == 1 {
            &sources[0]
        } else {
            &parent
        };
        let name = template
            .file_name()
            .unwrap_or(OsStr::new("Archive"))
            .to_string_lossy()
            .into_owned();
        let end = name.len();
        self.ops.compress = Some(CompressEdit {
            sources,
            parent,
            name: TextEdit::new(name, end),
            format: self.settings.compress_format,
            picking_format: false,
            invalid: false,
        });
        self.trace.emit(format_args!("files-compress-dialog"));
        self.operation_damage();
    }

    fn create_archive(&mut self) {
        let edit = self.ops.compress.as_mut().expect("compression dialog");

        if !valid_name(OsStr::new(edit.name.value())) {
            edit.invalid = true;
            return;
        }

        if self.ops.waiting.len() == super::QUEUE_LIMIT {
            self.report("Operations queue is full".into());
            return;
        }

        let edit = self.ops.compress.take().expect("compression dialog");
        self.enqueue(
            Compression {
                sources: edit.sources,
                parent: edit.parent,
                name: edit.name.value().into(),
                format: edit.format,
                levels: self.settings.compress_levels,
                archiver: self.settings.archiver.clone(),
                config: self.config.clone(),
            }
            .into_job(),
        );
    }

    pub(super) fn compress_key(&mut self, event: KeyEvent) -> bool {
        let Some(edit) = self.ops.compress.as_mut() else {
            return false;
        };

        match event.sym {
            bindings::ESC => self.ops.compress = None,
            bindings::ENTER => self.create_archive(),
            bindings::TAB | 0xfe20 => edit.picking_format = !edit.picking_format,
            bindings::LEFT | bindings::UP if edit.picking_format => edit.cycle(-1),
            bindings::RIGHT | bindings::DOWN if edit.picking_format => edit.cycle(1),
            _ if edit.picking_format => {}
            bindings::BACKSPACE => edit.name.backspace(),
            bindings::LEFT => edit.name.left(),
            bindings::RIGHT => edit.name.right(),
            bindings::HOME => edit.name.home(),
            bindings::END => edit.name.end(),
            97 if event.mods.ctrl() => edit.name.select_all(),
            _ if !event.mods.ctrl() && !event.mods.alt() && !event.mods.logo() => {
                if let Some(character) = event.text.filter(|character| !character.is_control()) {
                    edit.name.insert(character);
                }
            }
            _ => {}
        }

        self.operation_damage();

        true
    }

    pub(super) fn compress_click(&mut self, x: i32, y: i32) -> bool {
        let Some(edit) = self.ops.compress.as_mut() else {
            return false;
        };

        let card = Card::new(self.layout);

        if card.button(0).contains(x, y) {
            self.ops.compress = None;
        } else if card.button(1).contains(x, y) {
            self.create_archive();
        } else if let Some(index) =
            (0..ArchiveFormat::ALL.len()).find(|&index| card.format(index).contains(x, y))
        {
            edit.format = ArchiveFormat::ALL[index];
            edit.picking_format = true;
        } else if card.field().contains(x, y) {
            edit.picking_format = false;
        }

        self.operation_damage();

        true
    }
}

impl CompressEdit {
    fn cycle(&mut self, delta: isize) {
        let index = ArchiveFormat::ALL
            .iter()
            .position(|&format| format == self.format)
            .unwrap();
        self.format = ArchiveFormat::ALL
            [(index as isize + delta).rem_euclid(ArchiveFormat::ALL.len() as isize) as usize];
    }
}

impl Operations {
    pub(super) fn paint_compress(&self, brush: &mut Brush, layout: Layout) {
        let Some(edit) = &self.compress else {
            return;
        };

        let card = Card::new(layout);
        brush
            .painter
            .fill(layout.list.area(), 0, brush.theme.shadow);
        brush.painter.fill(card.0, 14, brush.theme.popover);
        brush.label_left(
            "Compress",
            Style::new(17, 650),
            card.line(10),
            brush.theme.text1,
        );
        let field = card.field();
        let style = Style::new(14, 500);
        brush.painter.fill(
            field,
            6,
            if edit.picking_format {
                brush.theme.track
            } else {
                brush.theme.focus
            },
        );
        brush.painter.fill(field.inset(1), 5, brush.theme.popover);
        let name = edit.name.value();
        let selection = edit.name.selection();
        let left = brush
            .text
            .measure(&name[..selection.start], style)
            .clamp(0, (field.width - 12).max(0));
        let right = brush
            .text
            .measure(&name[..selection.end], style)
            .clamp(0, (field.width - 12).max(0));

        if !edit.picking_format {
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
        }

        brush.label_left(name, style, field.inset(6), brush.theme.text1);
        let suffix = Rect::new(field.right() + 6, field.y, 56, field.height);
        brush.label_left(
            &format!(".{}", edit.format.suffix()),
            style,
            suffix,
            brush.theme.text2,
        );

        for (index, format) in ArchiveFormat::ALL.into_iter().enumerate() {
            Button::new(card.format(index), format.suffix()).paint(
                brush,
                State {
                    focus: edit.picking_format && edit.format == format,
                    selected: edit.format == format,
                    ..State::default()
                },
            );
        }

        if edit.invalid && !valid_name(OsStr::new(name)) {
            brush.label_left(
                "Enter an archive name",
                Style::new(12, 500),
                card.line(115),
                brush.theme.text2,
            );
        }

        for (index, label) in ["Cancel", "Create"].into_iter().enumerate() {
            Button::new(card.button(index), label).paint(brush, State::default());
        }
    }
}

struct Card(Rect);

impl Card {
    fn new(layout: Layout) -> Self {
        let area = layout.list.area();
        let width = (area.width - 24).clamp(1, 440);

        Self(Rect::new(
            area.x + (area.width - width) / 2,
            area.y + (area.height - 192) / 2,
            width,
            192,
        ))
    }

    fn line(&self, offset: i32) -> Rect {
        Rect::new(
            self.0.x + 16,
            self.0.y + offset,
            (self.0.width - 32).max(0),
            30,
        )
    }

    fn field(&self) -> Rect {
        let mut field = self.line(44);
        field.width = (field.width - 64).max(0);

        field
    }

    fn format(&self, index: usize) -> Rect {
        let line = self.line(82);
        let stride = line.width / 4;

        Rect::new(
            line.x + index as i32 * stride,
            line.y,
            (stride - 4).max(0),
            line.height,
        )
    }

    fn button(&self, index: usize) -> Rect {
        let line = self.line(146);
        let stride = line.width / 2;

        Rect::new(
            line.x + index as i32 * stride,
            line.y,
            (stride - 4).max(0),
            line.height,
        )
    }
}
