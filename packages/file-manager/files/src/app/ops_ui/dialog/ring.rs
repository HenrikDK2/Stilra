//! Answer buttons with an eased keyboard focus ring.

use files_ops::fileops::Answer;
use stilra_app::ui::{
    Brush,
    interact::State,
    widgets::{Button, DialogCard},
};

use stilra_ui::widgets::Decision;

use super::{
    super::{Operations, Target},
    modal,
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

    /// One trailing row: dismissive answers first as secondary buttons, the last
    /// as the primary (destructive when it replaces or deletes).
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
        let choices = dialog.choices();
        let last = choices.len().saturating_sub(1);

        for (index, (rect, &(answer, label))) in modal::answers(card, dialog)
            .into_iter()
            .zip(choices)
            .enumerate()
        {
            let button = Button::new(rect, label)
                .radius(8)
                .focus_gap(0)
                .focus_amount(ring(index))
                .pointer_tint(tint(Target::Answer(answer)));

            let button = match answer {
                Answer::Replace | Answer::Elevate => button.destructive(),
                _ if index == last => button.primary(),
                _ => button,
            };

            button.paint(brush, State::default());
        }
    }
}
