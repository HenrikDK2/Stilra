//! Picker text styles and the toolkit widgets drawn through the picker painter,
//! plus chips and key-value rows used by the region and consent overlays.
use super::painter::Painter;
use stilra_ui::{
    Rect, Rgba,
    interact::State,
    text::Style,
    widgets::{Button, Segmented, Toggle},
};

pub use stilra_ui::widgets::{Kind, segments};

pub const SMALL: Style = Style::new(12, 500);

impl Painter<'_> {
    pub fn button(&mut self, rect: Rect, label: &str, kind: Kind, state: State) {
        Button::new(rect, label)
            .kind(kind)
            .paint(&mut self.brush(), state);
    }

    /// Row of mutually exclusive segments; hit areas are [`segments`].
    pub fn segmented(
        &mut self,
        rect: Rect,
        labels: &[&str],
        selected: usize,
        focus: Option<usize>,
    ) {
        Segmented::new(rect, labels, selected).paint(&mut self.brush(), focus);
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

    /// Label and value row (key-value lists).
    pub fn row(&mut self, rect: Rect, label: &str, value: &str) {
        let width = rect.width - 76;
        let value = self.text.ellipsize(value, SMALL, width);

        self.label(label, SMALL, rect.x, rect.y, self.theme.text3);
        self.label(&value, SMALL, rect.x + 76, rect.y, self.theme.text1);
    }
}
