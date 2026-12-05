//! Picker text styles and the toolkit widgets drawn through the picker painter,
//! plus the picker's own key pills, chips and key-value rows.
use super::painter::Painter;
use stilra_ui::{
    Rect, Rgba,
    interact::State,
    text::Style,
    widgets::{Button, Segmented, Tab, Toggle},
};

pub use stilra_ui::widgets::{Kind, segments};

pub const BODY: Style = Style::new(13, 500);
pub const SMALL: Style = Style::new(12, 500);
pub const KEY: Style = Style::mono(11);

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

    pub fn tab(&mut self, rect: Rect, label: &str, state: State) {
        Tab::new(rect, label).paint(&mut self.brush(), state);
    }

    /// Small keycap or pick-key pill; accent fill only when `on`.
    pub fn pill(&mut self, rect: Rect, label: &str, on: bool) {
        let theme = self.theme;

        let (fill, ink) = if on {
            (theme.accent, theme.ink)
        } else {
            (theme.off, theme.text2)
        };

        self.fill(rect, rect.height / 2, fill);
        self.label_centered(label, KEY, rect, ink);
    }

    /// Solid glass pill with text (state tags, size readouts, notices).
    pub fn chip(&mut self, rect: Rect, label: &str, ink: Rgba) {
        self.fill(rect, rect.height / 2, self.theme.popover);
        self.ring(rect, rect.height / 2, 1, self.theme.border);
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
