use stilra_app::ui::{Rect, widgets::Decision};

use super::{Answer, Dialog, Layout, Operations, checkbox, modal, sheet};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Target {
    Confirm(Decision),
    Answer(Answer),
    All,
    CancelProgress,
    Pill,
    CompressFormat(usize),
    CompressSuffix,
    CompressEncrypt,
    CompressAction(usize),
    ExtractAction(bool, usize),
}

impl Operations {
    pub fn modal(&self) -> bool {
        self.sheet || self.overlay()
    }

    pub fn overlays_list(&self) -> bool {
        self.modal() || self.name.is_some()
    }

    pub(in crate::app::ops_ui) fn pill(&self, layout: Layout) -> Option<Rect> {
        self.active.as_ref()?;
        let footer = layout.footer;

        Some(Rect::new(
            footer.width / 2 - 84,
            footer.y + 3,
            168,
            footer.height - 6,
        ))
    }

    pub(super) fn pill_hit(&self, layout: Layout, x: i32, y: i32) -> bool {
        (!self.sheet || self.visible_dialog().is_none())
            && self.pill(layout).is_some_and(|area| area.contains(x, y))
    }

    pub(in crate::app) fn pointer_target(
        &self,
        layout: Layout,
        card: Option<Rect>,
        x: i32,
        y: i32,
    ) -> Option<Target> {
        if self.compress.is_some() {
            let target = self.compress_target(layout, x, y);

            if target.is_some() || self.compress_overlay() {
                return target;
            }
        }

        if let Some(target) = self.extract_target(layout, x, y) {
            return Some(target);
        }

        if self.extract_overlay() {
            return None;
        }

        if self.pill_hit(layout, x, y) {
            return Some(Target::Pill);
        }

        if !self.sheet || !layout.full.contains(x, y) {
            return None;
        }

        let card = card.unwrap_or_else(|| sheet(layout));

        match self.visible_dialog() {
            Some(
                Dialog::Launcher(_, confirm)
                | Dialog::Run(_, _, confirm)
                | Dialog::Delete(_, _, confirm)
                | Dialog::Elevate { confirm, .. },
            ) => confirm
                .hit(x, y, confirm.footer(card))
                .and_then(|choice| confirm.choose(choice))
                .map(Target::Confirm),
            Some(Dialog::Error {
                elevate: Some(_), ..
            }) if checkbox(card).contains(x, y) => Some(Target::All),
            Some(Dialog::Conflict { details, .. })
                if details.other_conflicts > 0 && checkbox(card).contains(x, y) =>
            {
                Some(Target::All)
            }

            Some(dialog) => modal::answers(card, dialog)
                .iter()
                .position(|rect| rect.contains(x, y))
                .map(|index| Target::Answer(dialog.choices()[index].0)),
            None => (self.active.is_some() && modal::cancel_progress(card).contains(x, y))
                .then_some(Target::CancelProgress),
        }
    }
}
