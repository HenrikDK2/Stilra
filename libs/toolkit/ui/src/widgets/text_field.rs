use crate::{Brush, IconKind, Rect, TextEdit, TextStorage, text::Style};

mod mask;

enum Background {
    Popover,
    Card,
    Unframed,
}

/// A themed single-line field. Text, password dots, caret and selection share
/// the same edit state.
///
/// ```ignore
/// TextField::new(bounds).placeholder("Search").paint(brush, &edit, focused);
/// TextField::new(bounds).password(true).paint(brush, &answer, focused);
/// ```
pub struct TextField<'a> {
    bounds: Rect,
    placeholder: &'a str,
    style: Style,
    radius: i32,
    padding: i32,
    reserved: i32,
    magnifier: Option<Rect>,
    background: Background,
    password: bool,
    error: bool,
    dot: i32,
    pop: f32,
}

impl<'a> TextField<'a> {
    pub fn new(bounds: Rect) -> Self {
        Self {
            bounds,
            placeholder: "",
            style: Style::new(14, 500),
            radius: 6,
            padding: 6,
            reserved: 0,
            magnifier: None,
            background: Background::Popover,
            password: false,
            error: false,
            dot: 8,
            pop: 1.0,
        }
    }

    /// Editable area of a large search header with a leading magnifier.
    pub fn search_entry(header: Rect) -> Rect {
        Rect::from_edges(
            header.x + 58,
            header.y + 2,
            header.right() - 20,
            header.bottom() - 2,
        )
    }

    /// An unframed entry with a leading magnifier, for a large search header.
    pub fn search(header: Rect) -> Self {
        Self {
            magnifier: Some(Rect::new(header.x + 20, header.y, 26, header.height)),
            ..Self::new(Self::search_entry(header))
                .style(Style::new(24, 450))
                .rounded(0, 0)
                .unframed()
        }
    }

    pub fn authentication(bounds: Rect, echo: bool) -> Self {
        Self::new(bounds)
            .rounded(10, 14)
            .style(Style::new(16, 500))
            .placeholder(if echo { "" } else { "Password" })
            .card()
            .password(!echo)
    }

    pub fn placeholder(mut self, placeholder: &'a str) -> Self {
        self.placeholder = placeholder;
        self
    }

    pub fn style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    pub fn rounded(mut self, radius: i32, padding: i32) -> Self {
        self.radius = radius;
        self.padding = padding;

        self
    }

    pub fn card(mut self) -> Self {
        self.background = Background::Card;
        self
    }

    /// Use the enclosing surface as the field background. The active caret
    /// and text selection still indicate where keyboard input goes.
    pub fn unframed(mut self) -> Self {
        self.background = Background::Unframed;
        self
    }

    pub fn password(mut self, masked: bool) -> Self {
        self.password = masked;
        self
    }

    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }

    /// Grow the newest password dot in: 0 starts small, 1 is full size.
    pub fn pop(mut self, amount: f32) -> Self {
        self.pop = amount.clamp(0.0, 1.0);
        self
    }

    pub fn reserve_right(mut self, width: i32) -> Self {
        self.reserved = width;
        self
    }

    pub fn scaled(mut self) -> Self {
        self.dot = (self.bounds.height / 5).max(2);
        self.radius = (self.bounds.height / 5).max(1);
        self.style = Style::new((self.bounds.height * 36 / 100).max(10), 400);

        self
    }

    /// Paint an inset field value with no caret or selection.
    pub fn paint_value(self, brush: &mut Brush, value: &str, focused: bool) {
        let theme = brush.theme;
        let border = if focused { theme.focus } else { theme.border };

        let fill = match self.background {
            Background::Card => theme.card,
            Background::Popover | Background::Unframed => theme.popover,
        };

        brush.painter.fill(self.bounds, self.radius, border);
        brush
            .painter
            .fill(self.bounds.inset(1), (self.radius - 1).max(0), fill);
        brush.label_left(
            value,
            self.style,
            self.bounds.inset(self.padding),
            theme.text1,
        );
    }

    /// Inline value that reveals its background on hover before editing begins.
    pub fn paint_inactive(self, brush: &mut Brush, value: &str, hovered: bool) {
        let theme = brush.theme;
        let label = Rect::from_edges(
            self.bounds.x + self.padding,
            self.bounds.y,
            self.bounds.right() - self.padding,
            self.bounds.bottom(),
        );

        if hovered {
            brush.painter.hover(self.bounds, self.radius, theme);
        }

        brush.label_left(value, self.style, label, theme.text1);
    }

    pub fn paint(self, brush: &mut Brush, edit: &TextEdit<impl TextStorage>, focused: bool) {
        let theme = brush.theme;

        if let Some(icon) = self.magnifier {
            brush
                .painter
                .glyph(0, IconKind::Search, icon, 23, theme.text2);
        }

        let fill = match self.background {
            Background::Card => theme.card,
            Background::Popover | Background::Unframed => theme.popover,
        };

        let border = if self.error {
            theme.danger
        } else if focused {
            theme.focus
        } else {
            theme.border
        };

        if !matches!(self.background, Background::Unframed) || self.error {
            brush.frame(self.bounds, self.radius, fill, Some(border));
        }

        let area = Rect::new(
            self.bounds.x + self.padding,
            self.bounds.y + 3,
            (self.bounds.width - 2 * self.padding - self.reserved).max(0),
            self.bounds.height - 6,
        );
        let hit = Rect {
            width: self.bounds.width.saturating_sub(self.reserved),
            ..self.bounds
        };

        if self.password && !edit.is_empty() {
            self.paint_mask(brush, hit, area, edit, focused);
        } else {
            edit.paint_content(brush, (hit, area), self.style, focused, self.placeholder);
        }
    }
}
