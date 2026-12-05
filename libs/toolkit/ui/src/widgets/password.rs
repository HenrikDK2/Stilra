use super::Brush;
use crate::{Rect, interact::State, text::Style};

/// Dot diameter and gap between dots, logical pixels.
const DOT: i32 = 8;
const GAP: i32 = 6;

/// Corner radius of the field.
const RADIUS: i32 = 10;

/// Typed password characters, wiped when cleared or dropped.
///
/// ```
/// use stilra_ui::widgets::Secret;
///
/// let mut secret = Secret::default();
/// secret.push('a');
/// secret.push('b');
/// secret.pop();
/// assert_eq!(secret.len(), 1);
/// assert_eq!(secret.reveal(), "a");
/// secret.clear();
/// assert!(secret.is_empty());
/// ```
#[derive(Default)]
pub struct Secret {
    chars: Vec<char>,
}

impl Secret {
    pub fn push(&mut self, ch: char) {
        self.chars.push(ch);
    }

    pub fn pop(&mut self) {
        if let Some(last) = self.chars.last_mut() {
            *last = '\0';
        }

        self.chars.pop();
    }

    pub fn len(&self) -> usize {
        self.chars.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    /// The text, for handing to an authenticator. The copy is the caller's to wipe.
    pub fn reveal(&self) -> String {
        self.chars.iter().collect()
    }

    /// Overwrites every character, then forgets them.
    pub fn clear(&mut self) {
        self.chars.fill('\0');
        self.chars.clear();
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Password entry box: one dot per typed character, an optional Caps Lock
/// hint and a red ring after a wrong password.
///
/// The app owns the typed text in a [`Secret`] and the shake animation: it
/// passes the current horizontal offset to [`offset`](Self::offset) each frame.
///
/// ```
/// use stilra_ui::Rect;
/// use stilra_ui::widgets::PasswordField;
///
/// let field = PasswordField::new(Rect::new(0, 0, 240, 40), 3)
///     .caps_lock(true)
///     .error(false)
///     .offset(-4);
/// assert_eq!(field.bounds(), Rect::new(-4, 0, 240, 40));
/// ```
#[derive(Clone, Copy, Debug)]
pub struct PasswordField {
    rect: Rect,
    dots: usize,
    caps: bool,
    error: bool,
    offset: i32,
    reserved: i32,
    scaled: bool,
}

impl PasswordField {
    /// Paint an authentication reply. Echoed text is shaped without entering
    /// the text cache. Hidden text is represented by password dots.
    pub fn paint_reply(
        brush: &mut Brush,
        rect: Rect,
        text: &str,
        echo: bool,
        error: bool,
        focus: bool,
    ) {
        if echo {
            brush.painter.fill(rect, RADIUS, brush.theme.card);
            let scale = brush.painter.scale();
            // Leave room for wide glyphs at the end of the field.
            let count = (rect.width.saturating_sub(12) / 20).max(0) as usize;
            let start = text
                .char_indices()
                .rev()
                .take(count)
                .last()
                .map_or(text.len(), |(index, _)| index);

            if let Some(label) =
                brush
                    .text
                    .transient_label(&text[start..], Style::new(16, 500), rect.height, scale)
            {
                label.draw(&mut brush.painter.canvas, rect, brush.theme.text1, scale);
            }
        } else {
            Self::new(rect, text.chars().count())
                .error(error)
                .paint(brush, State::default());
        }

        if focus {
            brush.painter.ring(rect, RADIUS, 2, brush.theme.focus);
        }
    }

    pub fn new(rect: Rect, dots: usize) -> Self {
        Self {
            rect,
            dots,
            caps: false,
            error: false,
            offset: 0,
            reserved: 0,
            scaled: false,
        }
    }

    /// Shows the Caps Lock hint.
    pub fn caps_lock(mut self, on: bool) -> Self {
        self.caps = on;
        self
    }

    /// Rings the field red.
    pub fn error(mut self, on: bool) -> Self {
        self.error = on;
        self
    }

    /// Moves the field sideways, for the wrong-password shake.
    pub fn offset(mut self, dx: i32) -> Self {
        self.offset = dx;
        self
    }

    /// Leaves room for a trailing control inside the field.
    pub fn reserve_right(mut self, width: i32) -> Self {
        self.reserved = width;
        self
    }

    /// Scale the corners, text and dots with the field height.
    pub fn scaled(mut self) -> Self {
        self.scaled = true;
        self
    }

    /// Where the field is drawn, shake included.
    pub fn bounds(&self) -> Rect {
        self.rect.offset(self.offset, 0)
    }

    pub fn paint(&self, brush: &mut Brush, state: State) {
        let theme = brush.theme;
        let rect = self.bounds();

        let ring = if self.error {
            theme.danger
        } else {
            theme.border
        };

        let radius = if self.scaled {
            (rect.height / 5).max(1)
        } else {
            RADIUS
        };
        brush.painter.fill(rect, radius, theme.card);
        brush.painter.ring(rect, radius, 1, ring);

        if self.dots == 0 {
            let hint = Rect::new(rect.x + 14, rect.y, (rect.width - 28).max(0), rect.height);

            let (placeholder, size, ink) = if self.scaled {
                (
                    "Enter Password",
                    (rect.height * 36 / 100).max(10),
                    theme.text2,
                )
            } else {
                ("Password", 16, theme.text3)
            };

            brush.label_left(placeholder, Style::new(size, 400), hint, ink);
        } else {
            self.paint_dots(brush, rect);
        }

        if self.caps {
            let hint = Rect::new(rect.right() - self.reserved - 92, rect.y, 84, rect.height);
            let style = Style::new(12, 500);

            brush
                .painter
                .label_ellipsized(brush.text, "Caps Lock", style, hint, theme.accent_text);
        }

        if state.focus {
            brush.painter.focus_ring(rect, radius, theme);
        }
    }

    /// Dots from the left edge; the newest ones stay visible when the row overflows.
    fn paint_dots(&self, brush: &mut Brush, rect: Rect) {
        let dot = if self.scaled {
            (rect.height / 5).max(2)
        } else {
            DOT
        };

        let gap = if self.scaled {
            (dot * 3 / 4).max(1)
        } else {
            GAP
        };
        let room = (rect.width - self.reserved - 28 - if self.caps { 92 } else { 0 }).max(dot);
        let fit = ((room + gap) / (dot + gap)).max(1) as usize;
        let hidden = self.dots.saturating_sub(fit);
        let y = rect.y + (rect.height - dot) / 2;

        for slot in 0..self.dots - hidden {
            let x = rect.x + 14 + slot as i32 * (dot + gap);

            brush
                .painter
                .fill(Rect::new(x, y, dot, dot), dot / 2, brush.theme.text1);
        }
    }
}
