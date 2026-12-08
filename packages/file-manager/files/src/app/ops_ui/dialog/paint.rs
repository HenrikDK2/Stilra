use std::sync::atomic::Ordering;

use files_ops::fileops::{Answer, Details, Kind as OperationKind};
use stilra_app::ui::{
    Brush, Rect, Text, Theme, Widgets,
    interact::State,
    text::Style,
    widgets::{DialogCard, Kind, OperationProgress},
};

use stilra_app::wl::Error;

use super::{Decision, Dialog, Layout, Operations, Target, actions, checkbox, sheet};

use crate::app::window::Window;

impl Window {
    pub(in crate::app) fn paint_confirmations(
        &mut self,
        operations: &Operations,
        layout: Layout,
        text: &mut Text,
        theme: &Theme,
        tint: &impl Fn(Target) -> f32,
    ) -> Result<bool, Error> {
        self.dialog_card = operations.dialog_card(layout, text);

        let Some(surface) = &mut self.dialog_surface else {
            return Ok(false);
        };

        if let Some(card) = self.dialog_card {
            let bounds = card.bounds();
            let area = Rect::new(0, 0, bounds.width, bounds.height);
            let local = DialogCard::within(area, bounds.height);

            if surface.paint_frosted(
                (&self.shell.shm, &self.shell.queue, &self.frost),
                bounds,
                self.target.scale(),
                Widgets::new(text, theme, &mut self.dialog_shapes),
                |brush| operations.paint_sheet_content(brush, local, tint),
            )? {
                return Ok(true);
            }
        }

        surface.hide();
        Ok(false)
    }
}

impl Operations {
    pub(in super::super) fn paint_sheet(
        &self,
        brush: &mut Brush,
        layout: Layout,
        separate: bool,
        tint: &impl Fn(Target) -> f32,
    ) {
        if separate {
            sheet(layout).paint_scrim(brush);
            return;
        }

        let card = self
            .dialog_card(layout, brush.text)
            .unwrap_or_else(|| sheet(layout));
        card.paint_scrim(brush);
        self.paint_sheet_content(brush, card, tint);
    }

    fn paint_sheet_content(
        &self,
        brush: &mut Brush,
        card: DialogCard,
        tint: &impl Fn(Target) -> f32,
    ) {
        let line = |offset| card.row(offset, 28);

        if let Some((confirm, title, body, button)) =
            self.visible_dialog().and_then(Dialog::confirmation)
        {
            let tints =
                [Decision::Cancel, Decision::Accept].map(|choice| tint(Target::Confirm(choice)));
            confirm.paint_card_feedback(brush, card, (title, &body), button, tints);
            return;
        }

        let title = match self.visible_dialog() {
            Some(Dialog::LargeExtract { .. }) => "Extract a large archive?",
            Some(Dialog::Conflict { .. }) => "Name already in use",
            Some(Dialog::Error { .. }) => "File operation stopped",
            Some(Dialog::Delete(..) | Dialog::Elevate { .. }) => unreachable!(),
            None => "File operations",
        };

        card.paint_content(brush, title, card.row(12, 28));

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
                paint_conflict(brush, card, details, *all, tint(Target::All));
            }
            Some(Dialog::Error {
                message,
                elevate,
                all,
                ..
            }) => {
                brush.label_left(message, Style::new(13, 450), line(50), brush.theme.text2);

                if let Some(kind) = elevate {
                    let hint = if *kind == OperationKind::Trash {
                        "Administrator rights cannot move it to Trash; they delete it permanently."
                    } else {
                        "Administrator rights can delete it permanently."
                    };
                    brush.label_left(hint, Style::new(12, 450), line(78), brush.theme.text2);
                    let hover = tint(Target::All);

                    if hover > 0.0 {
                        brush.painter.fill(
                            checkbox(card),
                            6,
                            brush.theme.card.lerp(brush.theme.soft, hover),
                        );
                    }

                    let label = format!(
                        "{} Apply to all remaining permission errors in this job",
                        if *all { "☑" } else { "☐" }
                    );
                    brush.label_left(
                        &label,
                        Style::new(12, 450),
                        checkbox(card),
                        brush.theme.text2,
                    );
                }
            }
            Some(Dialog::Delete(..) | Dialog::Elevate { .. }) => unreachable!(),
            None => {
                self.paint_progress(brush, line(52), card.footer(), tint(Target::CancelProgress))
            }
        }

        if let Some(dialog) = self.visible_dialog() {
            let choices = dialog.choices();

            let state = |answer| State {
                focus: dialog.selected() == Some(answer),
                ..State::default()
            };

            let buttons = actions(card, dialog);

            if matches!(dialog, Dialog::Conflict { .. }) {
                buttons.paint_feedback(
                    brush,
                    choices.iter().map(|&(answer, label)| {
                        let kind = if answer == Answer::Replace {
                            Kind::Destructive
                        } else {
                            Kind::Secondary
                        };
                        (label, kind, state(answer), tint(Target::Answer(answer)))
                    }),
                );
            } else {
                for (index, &(answer, label)) in choices.iter().enumerate() {
                    stilra_app::ui::widgets::Button::new(buttons.button(index), label)
                        .pointer_tint(tint(Target::Answer(answer)))
                        .paint(brush, state(answer));
                }
            }
        }
    }

    fn paint_progress(&self, brush: &mut Brush, description: Rect, footer: Rect, tint: f32) {
        if let Some(active) = &self.active {
            let archiving = matches!(
                active.kind,
                OperationKind::Extract | OperationKind::Compress
            );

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
                super::super::extract::progress_text(
                    &active.progress,
                    active.kind == OperationKind::Compress,
                )
            } else {
                format!(
                    "{} · {completed} of {total} items · {} MiB copied · {} queued",
                    active.kind.label(),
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
            OperationProgress::new(&label, done, total).paint_feedback(
                brush,
                description,
                footer,
                "Cancel operation",
                tint,
            );
        }
    }
}

fn paint_conflict(brush: &mut Brush, card: DialogCard, details: &Details, all: bool, tint: f32) {
    let line = |offset| card.row(offset, 28);

    let name = details
        .destination
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    brush.label_ellipsized(&name, Style::new(14, 600), line(44), brush.theme.text1);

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
        brush.label_ellipsized(&label, Style::new(12, 450), area, brush.theme.text2);
    }

    if details.other_conflicts > 0 {
        if tint > 0.0 {
            brush.painter.fill(
                checkbox(card),
                6,
                brush.theme.card.lerp(brush.theme.soft, tint),
            );
        }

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
