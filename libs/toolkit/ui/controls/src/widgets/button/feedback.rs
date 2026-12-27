use super::{Button, Kind, Rgba};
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

    /// Fill and, for secondary buttons, the border.
    pub fn backdrop(&self, brush: &mut Brush, state: State) {
        let theme = brush.theme;

        if self.kind == Kind::Glass {
            let fill = self.fill.unwrap_or(theme.glass);
            brush.prefiltered_glass(self.rect, self.radius, fill, true);
            return;
        }

        let fill = match (self.kind, state.disabled) {
            (_, true) => theme.off,
            (Kind::Primary, false) => theme.accent,
            (Kind::Secondary | Kind::Destructive, false) => theme.card,
            (Kind::Plain | Kind::Glass, false) => Rgba::default(),
        };

        brush
            .painter
            .fill(self.rect, self.radius, self.fill.unwrap_or(fill));

        if self.kind == Kind::Secondary {
            brush.painter.ring(self.rect, self.radius, 1, theme.border);
        }
    }

    /// Ring while focused.
    pub fn focus(&self, brush: &mut Brush, state: State) {
        let amount = self
            .focus_amount
            .unwrap_or(if state.focus { 1.0 } else { 0.0 });

        if amount > 0.0 {
            let mut color = brush.theme.focus;
            color.alpha = (f32::from(color.alpha) * amount) as u8;
            brush
                .painter
                .ring(self.rect.inset(-self.gap), self.radius + self.gap, 2, color);
        }
    }
}
