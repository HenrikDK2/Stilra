//! Buttons, segmented controls, toggles, key pills, chips and tabs.
use super::painter::{Painter, State};
use stilra_ui::{Rect, Rgba, text::Style};

pub const BODY: Style = Style::new(13, 500);
pub const SMALL: Style = Style::new(12, 500);
pub const KEY: Style = Style::mono(11);
pub const BUTTON: Style = Style::new(13, 650);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Secondary,
}

const BUTTON_RADIUS: i32 = 10;

impl Painter<'_> {
    pub fn button(&mut self, rect: Rect, label: &str, kind: Kind, state: State) {
        let theme = self.theme;

        let (fill, ink) = match (kind, state.disabled) {
            (_, true) => (theme.off, theme.text3),
            (Kind::Primary, false) => (theme.accent, theme.ink),
            (Kind::Secondary, false) => (theme.card, theme.text1),
        };

        self.fill(rect, BUTTON_RADIUS, fill);

        if kind == Kind::Secondary {
            self.ring(rect, BUTTON_RADIUS, 1, theme.border);
        }

        if state.hover && !state.disabled {
            self.hover(rect, BUTTON_RADIUS);
        }

        self.label_centered(label, BUTTON, rect, ink);

        if state.focus {
            self.focus_ring(rect, BUTTON_RADIUS);
        }
    }

    /// Row of mutually exclusive segments; returns nothing, hit areas are `segments`.
    pub fn segmented(
        &mut self,
        rect: Rect,
        labels: &[&str],
        selected: usize,
        focus: Option<usize>,
    ) {
        let theme = self.theme;

        self.fill(rect, 9, theme.card);
        self.ring(rect, 9, 1, theme.border);

        for (index, (label, cell)) in labels.iter().zip(segments(rect, labels.len())).enumerate() {
            let on = index == selected;

            if on {
                self.fill(cell.inset(2), 7, theme.soft);
                self.ring(cell.inset(2), 7, 2, theme.accent);
            }

            let ink = if on { theme.text1 } else { theme.text2 };

            self.label_centered(label, SMALL, cell, ink);

            if focus == Some(index) {
                self.focus_ring(cell, 8);
            }
        }
    }

    /// Switch with a knob; 36x20.
    pub fn toggle(&mut self, rect: Rect, on: bool, state: State) {
        let theme = self.theme;
        let track = rect.place(36, 20, 1., 0.5);
        let fill = if on { theme.accent } else { theme.off };

        self.fill(track, 10, fill);
        self.ring(track, 10, 1, theme.border);

        let knob_x = if on { track.right() - 17 } else { track.x + 3 };
        let knob_ink = if on { theme.ink } else { theme.text2 };

        self.fill(Rect::new(knob_x, track.y + 3, 14, 14), 7, knob_ink);

        if state.focus {
            self.focus_ring(track, 10);
        }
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

    /// Tab with an underline-free pill highlight when active.
    pub fn tab(&mut self, rect: Rect, label: &str, state: State) {
        let theme = self.theme;

        if state.selected {
            self.fill(rect, 10, theme.soft);
        } else if state.hover && !state.disabled {
            self.hover(rect, 10);
        }

        let ink = match (state.disabled, state.selected) {
            (true, _) => theme.text3,
            (false, true) => theme.accent_text,
            (false, false) => theme.text2,
        };

        self.label_centered(label, BUTTON, rect, ink);

        if state.focus {
            self.focus_ring(rect, 10);
        }
    }

    /// Label and value row (key-value lists).
    pub fn row(&mut self, rect: Rect, label: &str, value: &str) {
        let width = rect.width - 76;
        let value = self.text.ellipsize(value, SMALL, width);

        self.label(label, SMALL, rect.x, rect.y, self.theme.text3);
        self.label(&value, SMALL, rect.x + 76, rect.y, self.theme.text1);
    }
}

/// Equal-width cells of a segmented control.
pub fn segments(rect: Rect, count: usize) -> Vec<Rect> {
    let count = count.max(1) as i32;
    let width = rect.width / count;

    (0..count)
        .map(|index| Rect::new(rect.x + index * width, rect.y, width, rect.height))
        .collect()
}
