use super::Brush;
use crate::{IconKind, Rect, Rgba, interact::State, text::Style};

mod choice;
mod option;

/// One entry of a list: ellipsized text, a soft fill when `active` (the
/// current choice) and an outline when selected or focused.
///
/// ```text
/// use stilra_ui_lists::Rect;
/// use stilra_ui_lists::widgets::Row;
///
/// let row = Row::new(Rect::new(0, 0, 200, 24), "Speakers").active(true);
/// assert!(row.is_active());
/// let network = Row::choice(Rect::new(0, 0, 200, 28), "Home Wi-Fi", 0)
///     .active(true)
///     .note("Connected");
/// assert!(network.is_active());
/// let result = Row::new(Rect::new(0, 0, 300, 46), "Notes").detail("~/Documents");
/// assert!(!result.is_active());
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Row<'a> {
    rect: Rect,
    text: &'a str,
    style: Style,
    active: bool,
    pointer_tint: Option<f32>,
    choice: Option<Choice<'a>>,
    detail: &'a str,
    detail_style: Style,
    detail_ink: Option<Rgba>,
    leading: Option<Leading<'a>>,
    option: Option<bool>,
    hover: f32,
    reserve: i32,
}

/// Art at the leading edge of a two-line row.
#[derive(Clone, Copy, Debug)]
pub enum Leading<'a> {
    Icon(IconKind),
    /// Pixels fitted into a 30x32 frame with the given corner radius.
    Image((usize, usize), &'a [u32], i32),
}

#[derive(Clone, Copy, Debug)]
struct Choice<'a> {
    slot: usize,
    leading: Option<IconKind>,
    file_symbol: bool,
    insets: Option<(i32, i32)>,
    trailing: Option<IconKind>,
    note: &'a str,
    trailing_space: i32,
    highlight: bool,
    leading_badge: bool,
}

impl<'a> Row<'a> {
    pub fn new(rect: Rect, text: &'a str) -> Self {
        Self {
            rect,
            text,
            style: Style::new(13, 500),
            active: false,
            pointer_tint: None,
            choice: None,
            detail: "",
            detail_style: Style::new(13, 400),
            detail_ink: None,
            leading: None,
            option: None,
            hover: 0.0,
            reserve: 0,
        }
    }

    /// A selectable card with a title and a detail line; `active` marks the choice.
    pub fn option(rect: Rect, [title, detail]: [&'a str; 2]) -> Self {
        Self {
            detail,
            detail_style: Style::new(12, 450),
            option: Some(true),
            ..Self::new(rect, title)
        }
    }

    /// Dim an option that cannot be chosen.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.option = Some(enabled);
        self
    }

    /// A second, quieter line below the title.
    pub fn detail(mut self, detail: &'a str) -> Self {
        self.detail = detail;
        self
    }

    pub fn detail_style(mut self, style: impl Into<Style>) -> Self {
        self.detail_style = style.into();
        self
    }

    pub fn detail_ink(mut self, ink: Rgba) -> Self {
        self.detail_ink = Some(ink);
        self
    }

    /// Leave room after the label without moving a choice’s trailing icon.
    pub fn reserve_right(mut self, pixels: i32) -> Self {
        self.reserve = pixels;
        self
    }

    pub fn leading(mut self, leading: Leading<'a>) -> Self {
        self.leading = Some(leading);
        self
    }

    /// A choice row with a check beside the active option and room for icons or a note.
    pub fn choice(rect: Rect, text: &'a str, slot: usize) -> Self {
        Self {
            pointer_tint: None,
            choice: Some(Choice {
                slot,
                leading: None,
                file_symbol: false,
                trailing: None,
                note: "",
                trailing_space: 0,
                insets: None,
                highlight: false,
                leading_badge: false,
            }),
            ..Self::new(rect, text)
        }
    }

    pub fn leading_icon(mut self, icon: Option<IconKind>) -> Self {
        if let Some(choice) = &mut self.choice {
            choice.leading = icon;
            choice.file_symbol = false;
        }

        self
    }

    /// Use the same themed 18px artwork and built-in fallback as sidebar links.
    pub fn leading_file_symbol(mut self, icon: IconKind) -> Self {
        if let Some(choice) = &mut self.choice {
            choice.leading = Some(icon);
            choice.file_symbol = true;
        }
        self
    }

    /// Align choice columns to a tree without moving the row's focus or hover surface.
    /// Both positions are measured from the left edge of the row.
    pub fn leading_insets(mut self, icon_center: i32, label_start: i32) -> Self {
        if let Some(choice) = &mut self.choice {
            choice.insets = Some((icon_center, label_start));
        }
        self
    }

    /// Place the leading symbol on a small round badge.
    pub fn leading_badge(mut self, badge: bool) -> Self {
        if let Some(choice) = &mut self.choice {
            choice.leading_badge = badge;
        }

        self
    }

    /// Keep a caller-painted action at the trailing edge clear of the row label.
    pub fn trailing_space(mut self, pixels: i32) -> Self {
        if let Some(choice) = &mut self.choice {
            choice.trailing_space = pixels;
        }

        self
    }

    /// Mark the current choice with a tinted background and a leading accent.
    pub fn highlight_active(mut self) -> Self {
        if let Some(choice) = &mut self.choice {
            choice.highlight = true;
        }

        self
    }

    pub fn trailing_icon(mut self, icon: Option<IconKind>) -> Self {
        if let Some(choice) = &mut self.choice {
            choice.trailing = icon;
        }

        self
    }

    pub fn note(mut self, note: &'a str) -> Self {
        if let Some(choice) = &mut self.choice {
            choice.note = note;
        }

        self
    }

    pub fn style(mut self, style: impl Into<Style>) -> Self {
        self.style = style.into();
        self
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Hover amount (0..1) painted as a tint behind the row.
    pub fn pointer_tint(mut self, tint: f32) -> Self {
        self.pointer_tint = Some(tint);
        self.hover = tint;

        self
    }

    /// Fill, outline for `state.selected` or `state.focus`, then the text.
    pub fn paint(&self, brush: &mut Brush, state: State) {
        if let Some(choice) = self.choice {
            self.paint_choice(brush, state, choice);
            return;
        }

        if self.option.is_some() {
            self.paint_option(brush);
            return;
        }

        let theme = brush.theme;

        if self.active {
            brush.painter.fill(self.rect, 8, theme.soft);
        }

        if let Some(tint) = self.pointer_tint {
            brush.tint(self.rect, 8, theme.hover, tint);
        }

        if state.selected || state.focus {
            brush.painter.ring(self.rect, 8, 1, theme.focus);
        }

        if self.detail.is_empty() && self.leading.is_none() {
            brush.label_padded(self.text, self.style, self.rect, 2, theme.text1);
        } else {
            self.paint_lines(brush);
        }
    }

    /// Title, optional detail and leading art, laid out like a list result.
    fn paint_lines(&self, brush: &mut Brush) {
        let theme = brush.theme;
        let rect = self.rect;
        let mut left = 2;

        match self.leading {
            Some(Leading::Icon(icon)) => {
                let cell = Rect::new(rect.x + 10, rect.y, 24, rect.height);
                brush.painter.glyph(1, icon, cell, 21, theme.text2);
                left = 42;
            }
            Some(Leading::Image(size, pixels, radius)) => {
                let frame = Rect::new(rect.x + 7, rect.y + 7, 30, 32);
                brush.painter.image_fit(frame, radius, size, pixels);
                left = 42;
            }
            None => {}
        }

        let width = rect.width - left - 2 - self.reserve;
        let area = Rect::new(rect.x + left, rect.y, width, rect.height);

        if self.detail.is_empty() {
            brush.label_left(self.text, self.style, area, theme.text1);
            return;
        }

        let half = rect.height / 2;
        let top = Rect {
            height: half,
            ..area
        };

        let low = Rect {
            y: rect.y + half,
            height: rect.height - half,
            ..area
        };

        let ink = self.detail_ink.unwrap_or(theme.text2);
        brush.label_left(self.text, self.style, top, theme.text1);
        brush.label_left(self.detail, self.detail_style, low, ink);
    }
}

#[cfg(test)]
mod tests;
