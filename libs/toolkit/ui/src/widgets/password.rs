use super::Brush;
use crate::{
    Rect,
    interact::State,
    text::Style,
    text_edit::field::{caret_rect, paint_caret},
};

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
            let area = Rect::new(rect.x + 12, rect.y, (rect.width - 24).max(0), rect.height);
            Self::paint_visible(brush, area, text, Style::new(16, 500), focus);
        } else {
            Self::new(rect, text.chars().count())
                .error(error)
                .paint_with_caret(brush, State::default(), focus);
        }

        if focus {
            brush.painter.ring(rect, RADIUS, 2, brush.theme.focus);
        }
    }

    /// Paint an unmasked reply without retaining typed characters in text caches.
    pub fn paint_visible(brush: &mut Brush, area: Rect, text: &str, style: Style, focus: bool) {
        let scale = brush.painter.scale();
        let clip = brush.painter.clip();
        let width = scale.physical_span(area.x, area.width).1;
        let mut caret_x = area.x;
        brush.painter.set_clip(clip.intersection(area));

        if let Some(label) = brush.text.transient_label(text, style, area.height, scale) {
            let advance = label.advance();
            let scroll = (advance - (width - scale.physical(2)).max(0)).max(0);
            caret_x += scale.logical_ceil(advance - scroll);
            label.draw_left(
                &mut brush.painter.canvas,
                area,
                scroll,
                brush.theme.text1,
                scale,
            );
        }

        if focus {
            paint_caret(brush, caret_rect(area, caret_x), brush.theme.focus);
        }

        brush.painter.set_clip(clip);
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
        self.paint_with_caret(brush, state, state.focus);
    }

    /// Paint the field with independent control of caret and focus ring visibility.
    pub fn paint_with_caret(&self, brush: &mut Brush, state: State, caret: bool) {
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
        brush.frame(rect, radius, theme.card, Some(ring));

        let caret_x = if self.dots == 0 {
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
            hint.x
        } else {
            self.paint_dots(brush, rect)
        };

        if caret {
            paint_caret(brush, caret_rect(rect.inset(5), caret_x), theme.focus);
        }

        if self.caps {
            let hint = Rect::new(rect.right() - self.reserved - 92, rect.y, 84, rect.height);
            let style = Style::new(12, 500);

            brush.label_ellipsized("Caps Lock", style, hint, theme.accent_text);
        }

        if state.focus {
            brush.painter.focus_ring(rect, radius, theme);
        }
    }

    /// Dots from the left edge; the newest ones stay visible when the row overflows.
    fn paint_dots(&self, brush: &mut Brush, rect: Rect) -> i32 {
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
        let room = (rect.width - self.reserved - 30 - if self.caps { 92 } else { 0 }).max(dot);
        let fit = ((room + gap) / (dot + gap)).max(1) as usize;
        let hidden = self.dots.saturating_sub(fit);
        let y = rect.y + (rect.height - dot) / 2;

        for slot in 0..self.dots - hidden {
            let x = rect.x + 14 + slot as i32 * (dot + gap);

            brush
                .painter
                .fill(Rect::new(x, y, dot, dot), dot / 2, brush.theme.text1);
        }

        rect.x + 14 + (self.dots - hidden) as i32 * (dot + gap) - gap / 2
    }
}
