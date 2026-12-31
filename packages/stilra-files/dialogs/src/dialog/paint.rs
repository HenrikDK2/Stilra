use std::sync::atomic::Ordering;

use files_ops::fileops::Kind as OperationKind;
use stilra_app::ui::{
    Brush, Rect,
    widgets::{Modal, OperationProgress},
};

use super::{
    Decision, Dialog, Layout, Operations, Target, checkbox,
    conflict::{paint_check, paint_conflict},
    modal, sheet,
};

/// Cards drawn on the glass layer when no operation sheet is open.
pub type Overlay<'a> = Option<&'a dyn Fn(&mut Brush)>;

impl Operations {
    pub fn paint_sheet(
        &self,
        brush: &mut Brush,
        layout: Layout,
        separate: bool,
        tint: &impl Fn(Target) -> f32,
    ) {
        if separate {
            Modal::paint_scrim(brush, layout.full);
            return;
        }

        let card = self
            .dialog_card(layout, brush.text)
            .unwrap_or_else(|| sheet(layout));
        Modal::paint_scrim(brush, layout.full);
        self.paint_sheet_content(brush, card, tint);
    }

    pub fn paint_sheet_content(
        &self,
        brush: &mut Brush,
        card: Rect,
        tint: &impl Fn(Target) -> f32,
    ) {
        if let Some((confirm, title, body, button)) =
            self.visible_dialog().and_then(Dialog::confirmation)
        {
            let tints =
                [Decision::Cancel, Decision::Accept].map(|choice| tint(Target::Confirm(choice)));
            let now = stilra_sys::time::monotonic_ns();
            let rings = [0, 1].map(|index| self.ring.amount(index, now));
            confirm.focus_rings(rings).paint_card_feedback(
                brush,
                card,
                (title, &body),
                button,
                tints,
            );
            return;
        }

        let dialog = self.visible_dialog();
        let heading = modal::heading(dialog, brush.text, Modal::inner(card.width));
        let sheet = Modal::at(card, 1).with_heading(heading.height());
        sheet.paint_heading(brush, &heading);
        let content = sheet.content();

        match dialog {
            Some(Dialog::LargeExtract { .. }) => {}
            Some(Dialog::Conflict { details, all, .. }) => {
                paint_conflict(brush, card, details, *all, tint(Target::All));
            }
            Some(Dialog::Error {
                message,
                elevate,
                all,
                ..
            }) => {
                // The plain summary first; the raw path and tool text stay readable below.
                let mut area = content;
                area.y += Modal::paint_detail(brush, message, area, modal::MAX_DETAIL);

                if let Some(kind) = elevate {
                    area.y += modal::HINT_GAP;
                    Modal::paint_detail(brush, modal::elevate_hint(*kind), area, 2);
                    if self.paused.as_ref().is_some_and(|job| job.remaining() > 1) {
                        let label = "Apply to all remaining permission errors in this job";
                        paint_check(brush, checkbox(card), label, *all, tint(Target::All));
                    }
                }
            }
            Some(
                Dialog::Launcher(..)
                | Dialog::Run(..)
                | Dialog::Delete(..)
                | Dialog::Elevate { .. },
            ) => {
                unreachable!("painted as a confirmation")
            }
            None => self.paint_progress(
                brush,
                modal::progress_row(card),
                modal::cancel_progress(card),
                tint(Target::CancelProgress),
            ),
        }

        self.paint_answers(brush, card, tint);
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
                crate::extract::progress_text(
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
