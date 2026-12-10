use super::Brush;
use crate::{IconKind, Rect, Rgba, interact::State, text::Style};

mod toolbar;

/// Caption style of buttons and tabs.
pub const BUTTON: Style = Style::new(13, 400);

/// Which role a button plays.
///
/// ```text
/// use stilra_ui::{Rect, widgets::{Button, Kind}};
/// let remove = Button::new(Rect::default(), "Remove").kind(Kind::Destructive);
/// assert_eq!(remove.role(), Kind::Destructive);
/// ```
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
/// ```text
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
    face: Face,
    toolbar_feedback: Option<[f32; 2]>,
    danger_ink: bool,
    ink: Option<Rgba>,
    focus_amount: Option<f32>,
    enabled_amount: Option<f32>,
}

#[derive(Clone, Copy, Debug)]
enum Face {
    Caption,
    Icon {
        icon: IconKind,
        slot: usize,
    },
    Glyph {
        icon: IconKind,
        slot: usize,
        size: i32,
    },
    Inline(Style),
    LeadingIcon {
        icon: IconKind,
        slot: usize,
    },
    ToolbarCaption {
        trailing: Option<(IconKind, usize)>,
    },
    ToolbarIcon {
        icon: IconKind,
        slot: usize,
        split: Option<State>,
    },
    Swatch(Rgba),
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
            face: Face::Caption,
            toolbar_feedback: None,
            danger_ink: false,
            ink: None,
            focus_amount: None,
            enabled_amount: None,
        }
    }

    /// Eased enabled amount (0 disabled, 1 enabled) for an icon button's ink.
    pub fn enabled_amount(mut self, amount: f32) -> Self {
        self.enabled_amount = Some(amount.clamp(0.0, 1.0));
        self
    }

    /// Eased visibility (0..=1) of the focus ring, from [`Ease`](crate::interact::Ease).
    /// The ring then fades in and out instead of snapping; `state.focus` is ignored.
    pub fn focus_amount(mut self, amount: f32) -> Self {
        self.focus_amount = Some(amount.clamp(0.0, 1.0));
        self
    }

    /// Captionless tile of `fill`; the caller paints the content.
    pub fn tile(rect: Rect, fill: Rgba) -> Self {
        Self::new(rect, "").kind(Kind::Plain).fill(fill)
    }

    /// Compact tile for caller-painted content on a shared surface.
    pub fn flat_tile(rect: Rect) -> Self {
        Self::tile(rect, Rgba::default()).radius(8).focus_gap(0)
    }

    /// Round icon action. Use a stable glyph cache slot for each visible icon.
    pub fn icon(rect: Rect, icon: IconKind, slot: usize) -> Self {
        Self {
            face: Face::Icon { icon, slot },
            ..Self::new(rect, "").radius(rect.height / 2).focus_gap(0)
        }
    }

    /// Compact glyph action with secondary ink and no idle fill.
    pub fn glyph(rect: Rect, icon: IconKind, slot: usize, size: i32) -> Self {
        Self {
            face: Face::Glyph { icon, slot, size },
            ..Self::flat_tile(rect)
        }
    }

    /// Card action with a left-aligned caption.
    pub fn inline(rect: Rect, label: &'a str, style: impl Into<Style>) -> Self {
        Self {
            face: Face::Inline(style.into()),
            ..Self::new(rect, label).radius(8).kind(Kind::Plain)
        }
    }

    /// Full-width action with a leading icon and a left-aligned caption.
    pub fn leading_icon(rect: Rect, label: &'a str, icon: IconKind, slot: usize) -> Self {
        Self {
            face: Face::LeadingIcon { icon, slot },
            ..Self::new(rect, label).kind(Kind::Plain)
        }
    }

    /// Lay out square icon actions from the right, skipping unavailable actions.
    pub fn trailing<Actions>(
        row: Rect,
        gap: i32,
        first_slot: usize,
        actions: Actions,
    ) -> impl Iterator<Item = (usize, Self)>
    where
        Actions: IntoIterator<Item = (usize, Option<IconKind>)>,
        Actions::IntoIter: DoubleEndedIterator,
    {
        let mut right = row.right();

        actions.into_iter().rev().filter_map(move |(action, icon)| {
            let icon = icon?;
            let rect = Rect::new(right - row.height, row.y, row.height, row.height);
            right = rect.x - gap;

            Some((action, Self::icon(rect, icon, first_slot + action)))
        })
    }

    pub fn bounds(self) -> Rect {
        self.rect
    }

    pub fn label(mut self, label: &'a str) -> Self {
        self.label = label;
        self
    }

    pub fn primary(self) -> Self {
        self.kind(Kind::Primary)
    }

    pub fn destructive(self) -> Self {
        self.kind(Kind::Destructive)
    }

    /// Keep the button's chrome and use the theme's danger color for its caption.
    /// Caption colour replacing the one the kind picks (disabled stays muted).
    pub fn ink_color(mut self, ink: Rgba) -> Self {
        self.ink = Some(ink);
        self
    }

    pub fn danger_ink(mut self, enabled: bool) -> Self {
        self.danger_ink = enabled;
        self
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
        match self.face {
            Face::Caption => {
                self.backdrop(brush, state);
                self.hover(brush, state);
                self.caption(brush, state);
                self.focus(brush, state);
            }
            Face::Icon { icon, slot } => {
                let button = self
                    .kind(Kind::Plain)
                    .fill(self.fill.unwrap_or(brush.theme.card));
                button.backdrop(brush, state);
                button.hover(brush, state);
                button.focus(brush, state);

                let ink = match self.enabled_amount {
                    Some(amount) => brush.theme.text3.lerp(brush.theme.text1, amount),
                    None if state.disabled => brush.theme.text3,
                    None => brush.theme.text1,
                };

                brush.painter.glyph(slot, icon, self.rect, 18, ink);
            }
            Face::LeadingIcon { icon, slot } => self.paint_leading_icon(brush, state, icon, slot),
            Face::Glyph { icon, slot, size } => {
                self.hover(brush, state);
                self.focus(brush, state);
                brush
                    .painter
                    .glyph(slot, icon, self.rect, size, brush.theme.text2);
            }
            Face::Inline(style) => {
                let button = self.fill(self.fill.unwrap_or(brush.theme.card));
                button.backdrop(brush, state);
                button.hover(brush, state);
                brush.label_left(self.label, style, self.rect, self.ink(brush, state));
                button.focus(brush, state);
            }
            Face::ToolbarCaption { trailing } => self.paint_toolbar_caption(brush, state, trailing),
            Face::ToolbarIcon { icon, slot, split } => {
                self.paint_toolbar_icon(brush, state, icon, slot, split);
            }
            Face::Swatch(color) => self.paint_swatch(brush, color, state),
        }
    }

    fn paint_leading_icon(&self, brush: &mut Brush, state: State, icon: IconKind, slot: usize) {
        const ICON_SIZE: i32 = 20;
        const ICON_INSET: i32 = 14;
        const LABEL_INSET: i32 = 52;
        const LABEL: Style = Style::new(15, 500);

        let button = self.fill(self.fill.unwrap_or(brush.theme.card));
        button.backdrop(brush, state);
        button.hover(brush, state);

        let rect = self.rect;
        let glyph = Rect::new(rect.x + ICON_INSET, rect.y, ICON_SIZE, rect.height);
        let ink = self.ink(brush, state);
        brush.painter.glyph(slot, icon, glyph, ICON_SIZE, ink);

        let label = Rect::new(
            rect.x + LABEL_INSET,
            rect.y,
            rect.width - LABEL_INSET - ICON_INSET,
            rect.height,
        );
        brush.label_left(self.label, LABEL, label, ink);
        button.focus(brush, state);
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
        if state.disabled {
            return;
        }

        if let Some([amount, _]) = self.toolbar_feedback {
            brush.tint(self.rect, self.radius, brush.theme.hover, amount);

            // Past the hover plateau (0.65) the press deepens the tint: a visible, eased dip.
            let press = ((amount - 0.65) / 0.35).clamp(0.0, 1.0);
            brush.tint(self.rect, self.radius, Rgba::new(0, 0, 0, 48), press);
        } else if state.hover || state.pressed {
            brush.painter.hover(self.rect, self.radius, brush.theme);
        }
    }

    pub fn caption(&self, brush: &mut Brush, state: State) {
        let ink = self.ink(brush, state);
        brush
            .painter
            .caption(brush.text, self.label, BUTTON, self.rect, ink);
    }

    fn ink(&self, brush: &Brush, state: State) -> Rgba {
        let theme = brush.theme;

        if self.danger_ink {
            return theme.danger;
        }

        if let (Some(ink), false) = (self.ink, state.disabled) {
            return ink;
        }

        match (self.kind, state.disabled) {
            (_, true) => theme.text3,
            (Kind::Primary, false) => theme.ink,
            (Kind::Destructive, false) => Rgba::opaque(255, 140, 144),
            _ => theme.text1,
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
