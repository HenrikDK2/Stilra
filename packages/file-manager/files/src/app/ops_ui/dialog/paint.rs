use std::sync::atomic::Ordering;

use files_ops::fileops::{Details, Kind};
use stilra_app::ui::{
    Brush, Rect,
    interact::State,
    text::Style,
    widgets::{ButtonStrip, DialogCard, OperationProgress},
};

use super::{Dialog, Layout, Operations, checkbox, sheet};

impl Operations {
    pub(in super::super) fn paint_sheet(&self, brush: &mut Brush, layout: Layout) {
        let card = sheet(layout);
        let line = |offset| card.row(offset, 28);

        let title = match self.visible_dialog() {
            Some(Dialog::LargeExtract { .. }) => "Extract a large archive?",
            Some(Dialog::Conflict { .. }) => "Name already in use",
            Some(Dialog::Error { .. }) => "File operation stopped",
            Some(Dialog::Delete(Kind::EmptyTrash, ..)) => "Empty Trash?",
            Some(Dialog::Delete(..)) => "Delete permanently?",
            None => "File operations",
        };

        card.paint(brush, title);

        match self.visible_dialog() {
            Some(Dialog::LargeExtract { .. }) => {
                brush.label_left(
                    "Expanded size exceeds 1 GiB and is over 1,000 times the archive size.",
                    Style::new(13, 450),
                    line(50),
                    brush.theme.text2,
                );
            }
            Some(Dialog::Conflict { details, all, .. }) => {
                paint_conflict(brush, card, details, *all);
            }
            Some(Dialog::Error { message, .. }) => {
                brush.label_left(message, Style::new(13, 450), line(50), brush.theme.text2);
            }
            Some(Dialog::Delete(kind, paths, confirm)) => {
                let (label, button) = if *kind == Kind::EmptyTrash {
                    (
                        "Permanently delete items from Trash on all mounted volumes?".into(),
                        "Empty Trash",
                    )
                } else {
                    let count = paths.len();
                    let items = if count == 1 { "item" } else { "items" };
                    (
                        format!("Permanently delete {count} selected {items}?"),
                        "Delete permanently",
                    )
                };
                brush.label_left(&label, Style::new(13, 450), line(50), brush.theme.text2);
                confirm.paint(brush, card.footer(), ["Cancel", button], None);
            }
            None => self.paint_progress(brush, line(52), card.footer()),
        }

        if let Some(dialog) = self.visible_dialog() {
            let choices = dialog.choices();

            ButtonStrip::new(card.footer(), choices.len()).paint(
                brush,
                choices.iter().map(|&(answer, label)| {
                    (
                        label,
                        State {
                            focus: dialog.selected() == Some(answer),
                            ..State::default()
                        },
                    )
                }),
            );
        }
    }

    fn paint_progress(&self, brush: &mut Brush, description: Rect, footer: Rect) {
        if let Some(active) = &self.active {
            let archiving = matches!(active.label, "extract" | "compress");

            let (completed, total) = if archiving {
                (
                    active.progress.archive_done.load(Ordering::Relaxed),
                    active.progress.archive_files.load(Ordering::Relaxed),
                )
            } else {
                (
                    active.progress.completed.load(Ordering::Relaxed),
                    active
                        .total
                        .max(active.progress.total.load(Ordering::Relaxed)),
                )
            };
            let bytes = active.progress.bytes.load(Ordering::Relaxed);

            let label = if archiving {
                super::super::extract::progress_text(&active.progress, active.label == "compress")
            } else {
                format!(
                    "{} · {completed} of {total} items · {} MiB copied · {} queued",
                    active.label,
                    bytes / (1024 * 1024),
                    self.waiting.len()
                )
            };
            let archive_bytes = active.progress.archive_total.load(Ordering::Relaxed);

            let (done, total) = if archiving && archive_bytes != 0 {
                (bytes, archive_bytes)
            } else {
                (completed as u64, total as u64)
            };
            OperationProgress::new(&label, done, total).paint(
                brush,
                description,
                footer,
                "Cancel operation",
            );
        }
    }
}

fn paint_conflict(brush: &mut Brush, card: DialogCard, details: &Details, all: bool) {
    let line = |offset| card.row(offset, 28);

    let name = details
        .destination
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    brush.label_left(&name, Style::new(14, 600), line(44), brush.theme.text1);

    for (offset, title, metadata, newer, preview) in [
        (
            72,
            "Existing",
            &details.existing,
            details.existing_is_newer(),
            &details.existing_preview,
        ),
        (
            96,
            "Incoming",
            &details.incoming,
            details.newer(),
            &details.incoming_preview,
        ),
    ] {
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or_else(String::new, |time| {
                stilra_time::TimeZone::utc()
                    .local_time(time.as_secs() as i64)
                    .file_stamp()
            });
        let mut area = line(offset);
        let dimensions = preview.as_ref().map_or_else(String::new, |preview| {
            let scale = brush.painter.scale();
            let image = &preview.image;
            let edge = image.width.max(image.height);
            let width = (24 * image.width / edge).max(1) as i32;
            let height = (24 * image.height / edge).max(1) as i32;
            let picture = Rect::new(area.x, area.y + (area.height - height) / 2, width, height);
            brush.painter.canvas.blit(
                &image.pixels,
                image.width,
                image.height,
                picture.scaled(scale).into(),
            );
            area.x += 32;
            area.width -= 32;
            let (width, height) = preview.source_size;
            format!(" · {width}×{height}")
        });
        let label = format!(
            "{title} · {} bytes{dimensions} · {modified}{}",
            metadata.len(),
            if newer { " · NEWER" } else { "" }
        );
        brush.label_left(&label, Style::new(12, 450), area, brush.theme.text2);
    }

    if details.other_conflicts > 0 {
        let noun = if details.other_conflicts == 1 {
            "conflict"
        } else {
            "conflicts"
        };
        let label = format!(
            "{} Use this answer for the other {} {noun}",
            if all { "☑" } else { "☐" },
            details.other_conflicts,
        );
        brush.label_left(
            &label,
            Style::new(12, 450),
            checkbox(card),
            brush.theme.text2,
        );
    }

    brush.painter.hatch(card.row(151, 5), brush.theme.accent);
}
