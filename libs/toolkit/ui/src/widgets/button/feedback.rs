use super::{Button, Rgba};
use crate::{interact::State, widgets::Brush};

impl Button<'_> {
    /// Tint while hovered or pressed.
    pub fn hover(&self, brush: &mut Brush, state: State) {
        if state.disabled {
            return;
        }

        if let Some([amount, _]) = self.toolbar_feedback {
            brush.tint(self.rect, self.radius, brush.theme.hover, amount);

            // Past the hover plateau (0.65) the press deepens the tint: a visible, eased dip.
            if self.press_dip {
                let press = ((amount - 0.65) / 0.35).clamp(0.0, 1.0);
                brush.tint(self.rect, self.radius, Rgba::new(0, 0, 0, 48), press);
            }
        } else if state.hover || state.pressed {
            brush.painter.hover(self.rect, self.radius, brush.theme);
        }
    }
}
