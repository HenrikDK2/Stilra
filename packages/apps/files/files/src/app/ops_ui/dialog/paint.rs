use std::sync::atomic::Ordering;

use files_ops::fileops::Details;
use stilra_app::ui::{Brush, Rect, interact::State, text::Style, widgets::Button};

use super::{Dialog, Layout, Operations, checkbox, choice_rect, footer, sheet};

impl Operations {
    pub(in super::super) fn paint_sheet(&self, brush: &mut Brush, layout: Layout) {
        let card = sheet(layout);
        brush
            .painter
            .fill(layout.list.area(), 0, brush.theme.shadow);
        brush.painter.fill(card, 14, brush.theme.popover);
        let line = |offset| Rect::new(card.x + 16, card.y + offset, card.width - 32, 28);

        let title = match self.visible_dialog() {
            Some(Dialog::LargeExtract { .. }) => "Extract a large archive?",
            Some(Dialog::Conflict { .. }) => "Name already in use",
            Some(Dialog::Error { .. }) => "File operation stopped",
            Some(Dialog::Delete(..)) => "Delete permanently?",
            None => "File operations",
        };

        brush.label_left(title, Style::new(17, 650), line(12), brush.theme.text1);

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
            Some(Dialog::Delete(paths, confirm)) => {
                let label = format!("Delete {} selected items?", paths.len());
                brush.label_left(&label, Style::new(13, 450), line(50), brush.theme.text2);
                confirm.paint(brush, footer(card), ["Cancel", "Delete"], None);
            }
            None => self.paint_progress(brush, line(52), footer(card)),
        }

        if let Some(dialog) = self.visible_dialog() {
            let choices = dialog.choices();

            for (index, &(answer, label)) in choices.iter().enumerate() {
                Button::new(choice_rect(footer(card), choices.len(), index), label).paint(
                    brush,
                    State {
                        focus: dialog.selected() == Some(answer),
                        ..State::default()
                    },
                );
            }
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
                    active.total,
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
            brush.label_left(&label, Style::new(13, 450), description, brush.theme.text2);
            let bar = Rect::new(
                description.x,
                description.bottom() + 8,
                description.width,
                6,
            );
            brush.painter.fill(bar, 3, brush.theme.track);

            let archive_bytes = active.progress.archive_total.load(Ordering::Relaxed);

            let filled = if archiving && archive_bytes != 0 {
                (bar.width as u64)
                    .saturating_mul(bytes.min(archive_bytes))
                    .checked_div(archive_bytes)
            } else {
                (bar.width as u64)
                    .saturating_mul(completed.min(total) as u64)
                    .checked_div(total as u64)
            };

            if let Some(fill) = filled {
                brush.painter.fill(
                    Rect::new(bar.x, bar.y, fill as i32, bar.height),
                    3,
                    brush.theme.accent,
                );
            }

            Button::new(footer, "Cancel operation").paint(brush, State::default());
        }
    }
}

fn paint_conflict(brush: &mut Brush, card: Rect, details: &Details, all: bool) {
    let line = |offset| Rect::new(card.x + 16, card.y + offset, card.width - 32, 28);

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

    brush.painter.hatch(
        Rect::new(card.x + 16, card.y + 151, card.width - 32, 5),
        brush.theme.accent,
    );
}
