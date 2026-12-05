use stilra_app::ui::{
    Brush,
    interact::State,
    text::Style,
    widgets::{Button, DialogCard, progress_bar},
};

use stilra_udisks::flash::{Progress, Target};

use super::{Dialog, Flash, Layout, ROWS, Step, card, target_row};
use crate::app::list::bytes;

const LABEL: Style = Style::new(13, 500);
const DETAIL: Style = Style::new(12, 450);

impl Flash {
    pub(in crate::app) fn paint(&self, brush: &mut Brush, layout: Layout) {
        let Some(dialog) = &self.dialog else {
            return;
        };

        let card = card(layout);

        let title = match dialog.step {
            Step::Confirm(_) => "Erase drive and flash image?",
            _ => "Flash to drive",
        };

        card.paint(brush, title);

        let image = match dialog.size {
            Some(size) => format!("{} · {}", dialog.name, bytes(size)),
            None => dialog.name.clone(),
        };

        brush.label_left(&image, LABEL, card.row(45, 28), brush.theme.text1);
        dialog.paint_content(brush, card);
        dialog.paint_buttons(brush, card);
    }
}

impl Dialog {
    fn paint_content(&self, brush: &mut Brush, card: DialogCard) {
        let label = match &self.step {
            Step::Pick if self.size.is_none() => "Preparing image…".into(),
            Step::Pick => {
                self.paint_targets(brush, card);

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
                    LABEL,
                    card.row(112, 30),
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

        brush.label_left(&label, LABEL, card.row(74, 26), brush.theme.text2);
    }

    fn paint_targets(&self, brush: &mut Brush, card: DialogCard) {
        for (index, target) in self.targets.iter().skip(self.first).take(ROWS).enumerate() {
            let row = target_row(card, index);
            let enabled = self.fits(target);
            let selected = self.selected.as_ref() == Some(target);

            let fill = if selected {
                brush.theme.soft
            } else {
                brush.theme.card
            };

            let ink = if enabled {
                brush.theme.text1
            } else {
                brush.theme.text3
            };
            brush.painter.fill(row, 8, fill);

            if selected {
                brush.painter.ring(row, 8, 1, brush.theme.accent);
            }

            let details = if enabled {
                format!("{} · {}", bytes(target.size), target.device.display())
            } else {
                format!(
                    "{} · {} · Too small",
                    bytes(target.size),
                    target.device.display()
                )
            };
            let inner = row.inset(8);
            brush.label_left(
                drive_name(target),
                LABEL,
                stilra_app::ui::Rect {
                    height: 14,
                    ..inner
                },
                ink,
            );
            brush.label_left(
                &details,
                DETAIL,
                stilra_app::ui::Rect {
                    y: inner.y + 15,
                    height: 14,
                    ..inner
                },
                ink,
            );
        }
    }

    fn paint_buttons(&self, brush: &mut Brush, card: DialogCard) {
        let (labels, enabled) = match &self.step {
            Step::Pick => (["Cancel", "Flash"], self.selected.is_some()),
            Step::Confirm(target) => (["Back", "Erase and flash"], self.targets.contains(target)),
            Step::Finished(target, _) => (
                ["Close", "Eject"],
                target.as_ref().is_some_and(|target| self.can_eject(target)),
            ),
            Step::Active(..) | Step::Ejecting(_) | Step::Cancelling => {
                Button::new(card.footer(), "Cancel").paint(
                    brush,
                    State {
                        disabled: matches!(self.step, Step::Cancelling),
                        ..State::default()
                    },
                );
                return;
            }
        };

        self.buttons
            .accept_enabled(enabled)
            .paint(brush, card.footer(), labels, None);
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

fn paint_progress(brush: &mut Brush, card: DialogCard, progress: Progress) {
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
    brush.label_left(&label, LABEL, card.row(94, 30), brush.theme.text2);
    progress_bar(
        brush,
        card.row(138, 8),
        progress.bytes as f64 / progress.total as f64,
    );
}
