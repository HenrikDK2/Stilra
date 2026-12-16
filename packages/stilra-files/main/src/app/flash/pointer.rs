use super::{Decision, Flash, Layout, ROWS, Step, card, target_row};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum TargetHit {
    Drive(usize),
    Pick(Decision),
    Confirm(Decision),
    Done(Decision),
    Cancel,
}

impl Flash {
    pub(in crate::app) fn pointer_target(
        &self,
        layout: Layout,
        x: i32,
        y: i32,
    ) -> Option<TargetHit> {
        let dialog = self.dialog.as_ref()?;
        let card = card(layout);
        let hit = |enabled| {
            dialog
                .buttons
                .hit(x, y, card.footer())
                .and_then(|choice| dialog.buttons.accept_enabled(enabled).choose(choice))
        };

        match &dialog.step {
            Step::Pick => hit(dialog.selected.is_some())
                .map(TargetHit::Pick)
                .or_else(|| {
                    dialog
                        .targets
                        .iter()
                        .enumerate()
                        .skip(dialog.first)
                        .take(ROWS)
                        .find(|(index, target)| {
                            dialog.fits(target)
                                && target_row(card, index - dialog.first).contains(x, y)
                        })
                        .map(|(index, _)| TargetHit::Drive(index))
                }),
            Step::Confirm(target) => hit(dialog.targets.contains(target)).map(TargetHit::Confirm),
            Step::Finished(target, _) => hit(target
                .as_ref()
                .is_some_and(|target| dialog.can_eject(target)))
            .map(TargetHit::Done),
            Step::Active(..) | Step::Ejecting(_) => {
                card.cancel().contains(x, y).then_some(TargetHit::Cancel)
            }
            Step::Cancelling => None,
        }
    }
}
