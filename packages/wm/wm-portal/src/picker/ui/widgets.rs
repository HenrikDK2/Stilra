//! Picker text styles and the toolkit widgets drawn through the picker painter,
//! plus chips used by the region overlay.
use super::painter::Painter;
use stilra_ui::{
    Rect, Rgba,
    interact::State,
    text::Style,
    widgets::{Button, Toggle},
};

pub use stilra_ui::widgets::{Kind, segments};

pub const SMALL: Style = Style::new(12, 500);

impl Painter<'_> {
    pub fn button_feedback(
        &mut self,
        rect: Rect,
        label: &str,
        kind: Kind,
        state: State,
        tint: f32,
    ) {
        Button::new(rect, label)
            .kind(kind)
            .pointer_tint(tint)
            .paint(&mut self.brush(), state);
    }

    /// Switch with a knob; 36x20.
    pub fn toggle(&mut self, rect: Rect, on: bool, state: State) {
        Toggle::new(rect, on).paint(&mut self.brush(), state);
    }

    /// Solid glass pill with text (state tags, size readouts, notices).
    pub fn chip(&mut self, rect: Rect, label: &str, ink: Rgba) {
        self.brush().popover(rect, rect.height / 2, true);
        self.label_centered(label, SMALL, rect, ink);
    }
}
