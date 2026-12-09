//! Answer buttons with an eased keyboard focus ring.

use files_ops::fileops::Answer;
use stilra_app::ui::{
    Brush,
    interact::State,
    widgets::{Button, DialogCard, Kind},
};

use stilra_ui::widgets::Decision;

use super::{
    super::{Operations, Target},
    Dialog, actions,
};

impl Operations {
    /// Show the focus ring on the dialog's selected answer after a key press.
    pub(in crate::app) fn sync_ring(&mut self) {
        let Some(dialog) = self.visible_dialog() else {
            return;
        };

        let selected = dialog.selected();
        let mut stop = dialog
            .choices()
            .iter()
            .position(|&(a, _)| Some(a) == selected);

        if let Some((confirm, ..)) = dialog.confirmation() {
            stop = Some(usize::from(confirm.focus() == Decision::Accept));
        }

        self.ring
            .goto(stop.unwrap_or(0), stilra_sys::time::monotonic_ns());
    }

    pub(super) fn paint_answers(
        &self,
        brush: &mut Brush,
        card: DialogCard,
        tint: &impl Fn(Target) -> f32,
    ) {
        let Some(dialog) = self.visible_dialog() else {
            return;
        };

        let now = stilra_sys::time::monotonic_ns();
        let ring = |index: usize| self.ring.amount(index.min(7), now);
        let buttons = actions(card, dialog);
        let choices = dialog.choices();

        if matches!(dialog, Dialog::Conflict { .. }) {
            buttons.paint_eased(
                brush,
                choices.iter().enumerate().map(|(index, &(answer, label))| {
                    let kind = if answer == Answer::Replace {
                        Kind::Destructive
                    } else {
                        Kind::Secondary
                    };
                    let tint = tint(Target::Answer(answer));
                    (label, kind, State::default(), tint, Some(ring(index)))
                }),
            );
        } else {
            for (index, &(answer, label)) in choices.iter().enumerate() {
                Button::new(buttons.button(index), label)
                    .focus_amount(ring(index))
                    .pointer_tint(tint(Target::Answer(answer)))
                    .paint(brush, State::default());
            }
        }
    }
}
