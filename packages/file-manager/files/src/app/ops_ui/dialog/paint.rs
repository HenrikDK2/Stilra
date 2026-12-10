use std::sync::atomic::Ordering;

use files_ops::fileops::Kind as OperationKind;
use stilra_app::ui::{
    Brush, Rect, Text, Theme, Widgets,
    widgets::{DialogCard, Modal, OperationProgress},
};

use stilra_app::wl::Error;

use super::{
    Decision, Dialog, Layer, Layout, Operations, Target, checkbox,
    conflict::{paint_check, paint_conflict},
    modal, sheet,
};

use crate::app::window::Window;

/// Cards drawn on the glass layer when no operation sheet is open.
pub(in crate::app) type Overlay<'a> = Option<&'a dyn Fn(&mut Brush)>;

impl Window {
    pub(in crate::app) fn paint_confirmations(
        &mut self,
        operations: &Operations,
        layout: Layout,
        (text, theme): (&mut Text, &Theme),
        (tint, overlay): (&impl Fn(Target) -> f32, Overlay<'_>),
    ) -> Result<(bool, Layer), Error> {
        self.dialog_card = operations.dialog_card(layout, text);
        self.overlay_layer = Layer::All;

        let Some(surface) = &mut self.dialog_surface else {
            return Ok((false, Layer::All));
        };

        if let (None, Some(draw)) = (self.dialog_card, overlay) {
            // Window-sized and input-transparent: only the cards' glass is
            // frosted, and open dropdowns may extend past their card.
            let full = layout.full;
            let bounds = Rect::new(0, 0, full.right(), full.bottom());

            if surface.paint_frosted(
                (&self.shell.shm, &self.shell.queue, &self.frost),
                bounds,
                self.target.scale(),
                Widgets::new(text, theme, &mut self.dialog_shapes),
                draw,
            )? {
                self.overlay_layer = Layer::Scrim;
                return Ok((false, Layer::Scrim));
            }
        }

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
                return Ok((true, Layer::All));
            }
        }

        surface.hide();
        Ok((false, Layer::All))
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
        let sheet = modal::modal(card);
        sheet.paint(brush, dialog.map_or("File operations", Dialog::title));
        let content = sheet.content();

        match dialog {
            Some(Dialog::LargeExtract { .. }) => {
                Modal::paint_body(brush, modal::LARGE_EXTRACT, content, 3);
            }
            Some(Dialog::Conflict { details, all, .. }) => {
                paint_conflict(brush, card, details, *all, tint(Target::All));
            }
            Some(Dialog::Error {
                human,
                message,
                elevate,
                all,
                ..
            }) => {
                // The plain summary first; the raw path and tool text stay readable below.
                let mut area = content;
                Self::paint_human(brush, human, &mut area);
                area.y += modal::DETAIL_GAP;
                area.y += Modal::paint_detail(brush, message, area, modal::MAX_DETAIL);

                if let Some(kind) = elevate {
                    area.y += modal::HINT_GAP;
                    Modal::paint_detail(brush, modal::elevate_hint(*kind), area, 2);
                    let label = "Apply to all remaining permission errors in this job";
                    paint_check(brush, checkbox(card), label, *all, tint(Target::All));
                }
            }
            Some(Dialog::Delete(..) | Dialog::Elevate { .. }) => unreachable!(),
            None => self.paint_progress(
                brush,
                modal::progress_row(card),
                modal::cancel_progress(card),
                tint(Target::CancelProgress),
            ),
        }

        self.paint_answers(brush, card, tint);
    }

    fn paint_human(brush: &mut Brush, human: &str, area: &mut Rect) {
        let color = brush.theme.text1;
        let lines = brush
            .text
            .wrap(human, Modal::BODY, Modal::wrap_width(area.width), 3)
            .to_vec();

        for line in &lines {
            let row = Rect::new(area.x, area.y, area.width, Modal::BODY_LINE);
            brush.label_left(line, Modal::BODY, row, color);
            area.y += Modal::BODY_LINE;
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
