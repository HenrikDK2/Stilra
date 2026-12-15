use stilra_app::ui::{Rect, TextEdit, widgets::DialogFrame};

use super::Dialog;

impl Dialog {
    pub(in super::super) fn name_edit(&mut self) -> Option<&mut TextEdit> {
        self.state.name_active().then_some(&mut self.state.name)
    }

    pub(in super::super) fn caret_deadline(&mut self, now: u64) -> Option<u64> {
        let focused = self.state.name_active();
        let (deadline, damage) =
            stilra_app::text_field::advance(&mut self.state.name, focused, now);
        if let Some(rect) = damage {
            self.damage.add(rect);
        }

        if self.state.copy.status.expire(now) {
            self.invalidate();
        }
        deadline
            .into_iter()
            .chain(self.state.copy.status.deadline())
            .min()
    }

    pub(super) fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.size.width as i32, self.size.height as i32)
    }

    pub(super) fn frame(&self) -> DialogFrame {
        DialogFrame::new(self.bounds()).with_header(76)
    }

    pub(super) fn invalidate(&mut self) {
        self.damage.add(self.bounds());
    }
}
