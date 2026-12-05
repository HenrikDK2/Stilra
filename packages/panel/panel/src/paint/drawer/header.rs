use super::{Content, Marks, Painter, Rect, State};

impl Painter<'_> {
    pub(super) fn drawer_header(&mut self, content: &mut Content, row: Rect, marks: Marks) {
        if let Some(battery) = marks.battery {
            self.battery_pill(content, row, battery);
        }

        let theme = &content.config.theme;

        for (slot, button) in marks.actions.buttons(row) {
            let state = State {
                hover: marks.hover == Some(slot),
                focus: marks.focus == Some(slot),
                ..State::default()
            };

            button.paint(&mut self.brush(&mut content.text, theme), state, 190 + slot);
        }
    }
}
