use stilra_app::ui::{
    Brush, IconKind, Rect,
    interact::State,
    widgets::{Button, DialogHeading, Modal, Row, progress_bar},
};

use stilra_udisks::flash::{Progress, Target};

use super::{
    Decision, Dialog, Flash, Layout, ROWS, Step, TargetHit, card,
    sheet::{BODY, LINE, Sheet},
    target_row,
};

use crate::app::list::bytes;
use crate::app::ops_ui::Layer;

impl Flash {
    pub(in crate::app) fn drag_area(&self, layout: Layout) -> Option<(Rect, Rect)> {
        self.dialog.as_ref()?;
        let bounds = card(layout).modal().bounds();
        Some((bounds, Modal::drag_heading(bounds)))
    }

    pub(in crate::app) fn paint(
        &self,
        brush: &mut Brush,
        layout: Layout,
        layer: Layer,
        tint: &impl Fn(TargetHit) -> f32,
    ) {
        let Some(dialog) = &self.dialog else {
            return;
        };

        if layer.scrim() {
            Modal::paint_scrim(brush, layout.full);
        }

        if !layer.card() {
            return;
        }

        let card = card(layout);

        let title = match dialog.step {
            Step::Confirm(_) => "Erase drive and flash image?",
            _ => "Flash to drive",
        };

        let image = match dialog.size {
            Some(size) => format!("{} · {}", dialog.name, bytes(size)),
            None => dialog.name.clone(),
        };

        let heading = DialogHeading::new(IconKind::UsbDrive, title, &image);
        card.modal().paint_heading(brush, &heading);
        dialog.paint_content(brush, card, tint);
        dialog.paint_buttons(brush, card, tint);
    }
}

impl Dialog {
    fn paint_content(&self, brush: &mut Brush, card: Sheet, tint: &impl Fn(TargetHit) -> f32) {
        let label = match &self.step {
            Step::Pick if self.size.is_none() => "Preparing image…".into(),
            Step::Pick => {
                self.paint_targets(brush, card, tint);

                if self.targets.is_empty() {
                    "No eligible removable drives".into()
                } else if self.targets.len() > ROWS {
                    format!(
                        "Choose a drive · {}–{} of {}",
                        self.first + 1,
                        (self.first + ROWS).min(self.targets.len()),
                        self.targets.len()
                    )
                } else {
                    "Choose a drive".into()
                }
            }
            Step::Confirm(target) => {
                brush.label_left(
                    &description(target),
                    Modal::BODY,
                    card.line(BODY, 30),
                    brush.theme.text1,
                );
                "All data on this drive will be erased.".into()
            }
            Step::Active(_, Some(progress)) => {
                paint_progress(brush, card, *progress);
                return;
            }
            Step::Active(..) => "Preparing drive…".into(),
            Step::Cancelling => "Cancelling…".into(),
            Step::Finished(_, message) => message.clone(),
            Step::Ejecting(_) => "Ejecting drive…".into(),
        };

        brush.label_left(&label, Modal::BODY, card.line(0, LINE), brush.theme.text2);
    }

    fn paint_targets(&self, brush: &mut Brush, card: Sheet, tint: &impl Fn(TargetHit) -> f32) {
        for (index, target) in self.targets.iter().skip(self.first).take(ROWS).enumerate() {
            let row = target_row(card, index);
            let enabled = self.fits(target);
            let selected = self.selected.as_ref() == Some(target);

            let details = if enabled {
                format!("{} · {}", bytes(target.size), target.device.display())
            } else {
                format!(
                    "{} · {} · Too small",
                    bytes(target.size),
                    target.device.display()
                )
            };

            let hover = if enabled {
                tint(TargetHit::Drive(self.first + index))
            } else {
                0.0
            };
            Row::option(row, [drive_name(target), &details])
                .active(selected)
                .enabled(enabled)
                .pointer_tint(hover)
                .paint(brush, State::default());
        }
    }

    fn paint_buttons(&self, brush: &mut Brush, card: Sheet, tint: &impl Fn(TargetHit) -> f32) {
        let (labels, enabled, key): (_, _, fn(Decision) -> TargetHit) = match &self.step {
            Step::Pick => (
                ["Cancel", "Flash"],
                self.selected.is_some(),
                TargetHit::Pick,
            ),
            Step::Confirm(target) => (
                ["Back", "Erase and flash"],
                self.targets.contains(target),
                TargetHit::Confirm,
            ),
            Step::Finished(target, _) => (
                ["Close", "Eject"],
                target.as_ref().is_some_and(|target| self.can_eject(target)),
                TargetHit::Done,
            ),
            Step::Active(..) | Step::Ejecting(_) | Step::Cancelling => {
                Button::new(card.cancel(), "Cancel")
                    .radius(8)
                    .focus_gap(0)
                    .pointer_tint(tint(TargetHit::Cancel))
                    .paint(
                        brush,
                        State {
                            disabled: matches!(self.step, Step::Cancelling),
                            ..State::default()
                        },
                    );
                return;
            }
        };

        self.buttons.accept_enabled(enabled).paint_feedback(
            brush,
            card.footer(),
            labels,
            [Decision::Cancel, Decision::Accept].map(|choice| tint(key(choice))),
        );
    }
}

fn drive_name(target: &Target) -> &str {
    if target.name.is_empty() {
        "Removable drive"
    } else {
        &target.name
    }
}

fn description(target: &Target) -> String {
    format!("{} · {}", drive_name(target), target.device.display())
}

fn paint_progress(brush: &mut Brush, card: Sheet, progress: Progress) {
    let phase = if progress.verifying {
        "Verifying"
    } else {
        "Writing"
    };
    let rate = progress.bytes as f64 / progress.elapsed.as_secs_f64();

    let label = if rate.is_finite() && rate > 0.0 {
        let eta = (progress.total.saturating_sub(progress.bytes) as f64 / rate).ceil() as u64;
        format!("{phase} · {}/s · {eta}s left", bytes(rate as u64))
    } else {
        format!("{phase}…")
    };
    brush.label_left(
        &label,
        Modal::BODY,
        card.line(BODY, LINE),
        brush.theme.text2,
    );
    progress_bar(
        brush,
        card.line(BODY + LINE + 12, 8),
        progress.bytes as f64 / progress.total as f64,
    );
}
