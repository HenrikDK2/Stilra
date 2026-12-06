use super::Brush;
use crate::{Rect, Rgba, interact::State, text::Style};

/// Caption style of buttons and tabs.
pub const BUTTON: Style = Style::new(13, 400);

/// Which role a button plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Accent fill: the main action.
    Primary,
    /// Neutral fill with red ink for an irreversible action.
    Destructive,
    /// Card fill with a border.
    Secondary,
    /// Fill and ink chosen by the caller ([`Button::fill`]); no border.
    Plain,
}

/// Rounded button with a caption, hover tint and focus ring.
///
/// [`Button::paint`] draws everything in the usual order. Tiles whose content
/// the caller paints itself use the pieces: [`backdrop`](Button::backdrop),
/// then [`hover`](Button::hover) and [`focus`](Button::focus) before or after
/// the content.
///
/// ```
/// use stilra_ui::Rect;
/// use stilra_ui::widgets::{Button, Kind};
///
/// let cancel = Button::new(Rect::new(0, 0, 90, 32), "Cancel");
/// let share = Button::new(Rect::new(100, 0, 90, 32), "Share").primary();
/// assert_eq!(share.role(), Kind::Primary);
/// assert_eq!(cancel.role(), Kind::Secondary);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Button<'a> {
    rect: Rect,
    label: &'a str,
    kind: Kind,
    radius: i32,
    fill: Option<Rgba>,
    gap: i32,
}

impl<'a> Button<'a> {
    pub fn new(rect: Rect, label: &'a str) -> Self {
        Self {
            rect,
            label,
            kind: Kind::Secondary,
            radius: 10,
            fill: None,
            gap: 4,
        }
    }

    /// Captionless tile of `fill`; the caller paints the content.
    pub fn tile(rect: Rect, fill: Rgba) -> Self {
        Self::new(rect, "").kind(Kind::Plain).fill(fill)
    }

    pub fn primary(self) -> Self {
        self.kind(Kind::Primary)
    }

    pub fn destructive(self) -> Self {
        self.kind(Kind::Destructive)
    }

    pub fn kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }

    pub fn radius(mut self, radius: i32) -> Self {
        self.radius = radius;
        self
    }

    /// Replaces the fill the kind would pick.
    pub fn fill(mut self, fill: Rgba) -> Self {
        self.fill = Some(fill);
        self
    }

    /// Distance of the focus ring's outer edge from the button (default 4).
    pub fn focus_gap(mut self, gap: i32) -> Self {
        self.gap = gap;
        self
    }

    pub fn role(&self) -> Kind {
        self.kind
    }

    /// Fill, border, hover tint, caption and focus ring.
    pub fn paint(&self, brush: &mut Brush, state: State) {
        self.backdrop(brush, state);
        self.hover(brush, state);
        self.caption(brush, state);
        self.focus(brush, state);
    }

    /// Fill and, for secondary buttons, the border.
    pub fn backdrop(&self, brush: &mut Brush, state: State) {
        let theme = brush.theme;

        let fill = match (self.kind, state.disabled) {
            (_, true) => theme.off,
            (Kind::Primary, false) => theme.accent,
            (Kind::Secondary | Kind::Destructive, false) => theme.card,
            (Kind::Plain, false) => Rgba::default(),
        };

        brush
            .painter
            .fill(self.rect, self.radius, self.fill.unwrap_or(fill));

        if self.kind == Kind::Secondary {
            brush.painter.ring(self.rect, self.radius, 1, theme.border);
        }
    }

    /// Tint while hovered or pressed.
    pub fn hover(&self, brush: &mut Brush, state: State) {
        if (state.hover || state.pressed) && !state.disabled {
            brush.painter.hover(self.rect, self.radius, brush.theme);
        }
    }

    pub fn caption(&self, brush: &mut Brush, state: State) {
        let theme = brush.theme;

        let ink = match (self.kind, state.disabled) {
            (_, true) => theme.text3,
            (Kind::Primary, false) => theme.ink,
            (Kind::Destructive, false) => Rgba::opaque(255, 140, 144),
            _ => theme.text1,
        };

        brush
            .painter
            .caption(brush.text, self.label, BUTTON, self.rect, ink);
    }

    /// Ring while focused.
    pub fn focus(&self, brush: &mut Brush, state: State) {
        if state.focus {
            brush
                .painter
                .focus_ring_gap(self.rect, self.radius, self.gap, brush.theme);
        }
    }
}
