use std::{ffi::OsStr, path::PathBuf, sync::atomic::Ordering};

use files_ops::{
    compress::{ArchiveFormat, Compression, valid_name},
    fileops::Kind,
};

use stilra_app::{
    ui::{
        Brush, TextEdit,
        interact::State,
        text::Style,
        widgets::{ButtonStrip, DialogCard, SuffixField},
    },
    wl::KeyEvent,
};

use super::{
    super::{bindings, layout::Layout},
    Active, App, Operations,
};

pub(super) fn archive_pill(active: &Active) -> String {
    let progress = &active.progress;
    let count = progress.archive_done.load(Ordering::Relaxed);

    if active.kind == Kind::Extract {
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

impl CompressEdit {
    pub(super) fn text_edit(&mut self) -> Option<&mut TextEdit> {
        (!self.picking_format).then_some(&mut self.name)
    }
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
            _ => {
                stilra_app::text_field::key(&mut edit.name, event);
            }
        }

        self.operation_damage();

        true
    }

    pub(super) fn compress_click(&mut self, x: i32, y: i32) -> bool {
        let Some(edit) = self.ops.compress.as_mut() else {
            return false;
        };

        let card = card(self.layout);
        let buttons = actions(card);

        if buttons.button(0).contains(x, y) {
            self.ops.compress = None;
        } else if buttons.button(1).contains(x, y) {
            self.create_archive();
        } else if let Some(index) = formats(card).hit(x, y) {
            edit.format = ArchiveFormat::ALL[index];
            edit.picking_format = true;
        } else if field(card).input().contains(x, y) {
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
    pub(super) fn compress_target(&self, layout: Layout, x: i32, y: i32) -> Option<super::Target> {
        let card = card(layout);
        actions(card)
            .hit(x, y)
            .map(super::Target::CompressAction)
            .or_else(|| formats(card).hit(x, y).map(super::Target::CompressFormat))
    }

    pub(super) fn paint_compress(
        &self,
        brush: &mut Brush,
        layout: Layout,
        tint: &impl Fn(super::Target) -> f32,
    ) {
        use stilra_app::ui::widgets::Button;
        let Some(edit) = &self.compress else {
            return;
        };

        let card = card(layout);
        card.paint_title(brush, "Compress", card.row(10, 30));
        field(card).paint(
            brush,
            &edit.name,
            &format!(".{}", edit.format.suffix()),
            !edit.picking_format,
        );

        for (index, format) in ArchiveFormat::ALL.into_iter().enumerate() {
            Button::new(formats(card).button(index), format.suffix())
                .pointer_tint(tint(super::Target::CompressFormat(index)))
                .paint(
                    brush,
                    State {
                        focus: edit.picking_format && edit.format == format,
                        selected: edit.format == format,
                        ..State::default()
                    },
                );
        }

        if edit.invalid && !valid_name(OsStr::new(edit.name.value())) {
            brush.label_left(
                "Enter an archive name",
                Style::new(12, 500),
                card.row(115, 30),
                brush.theme.text2,
            );
        }

        for (index, label) in ["Cancel", "Create"].into_iter().enumerate() {
            Button::new(actions(card).button(index), label)
                .pointer_tint(tint(super::Target::CompressAction(index)))
                .paint(brush, State::default());
        }
    }
}

fn card(layout: Layout) -> DialogCard {
    DialogCard::centered(layout.list.area(), 440, 192)
}

fn field(card: DialogCard) -> SuffixField {
    SuffixField::new(card.row(44, 30))
}

fn formats(card: DialogCard) -> ButtonStrip {
    ButtonStrip::new(card.row(82, 30), ArchiveFormat::ALL.len())
}

fn actions(card: DialogCard) -> ButtonStrip {
    ButtonStrip::new(card.row(146, 30), 2)
}
