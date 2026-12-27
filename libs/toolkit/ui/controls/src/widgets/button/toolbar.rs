use crate::{Scale, Text};

use super::{BUTTON, Brush, Button, Face, IconKind, Kind, Rect, Rgba, State, Style};

const CAPTION: Style = Style::new(12, 550);
const TOOL_ICON: i32 = 18;
const CAPTION_GAP: i32 = 8;
const CAPTION_INSET: i32 = 12;
const OPTICAL_SHIFT: i32 = 1;

fn caption_width(text: &mut Text, label: &str, scale: Scale) -> i32 {
    scale.logical_ceil(text.measure(label, CAPTION.scaled(scale)))
}

impl<'a> Button<'a> {
    /// Set the sampled tint for a single action, including its exit transition.
    /// ```
    /// use stilra_ui_controls::{Rect, widgets::Button};
    /// let button = Button::new(Rect::new(0, 0, 80, 32), "Open").pointer_tint(0.65);
    /// ```
    pub fn pointer_tint(self, amount: f32) -> Self {
        self.toolbar_feedback(amount, 0.0)
    }

    /// Sampled tint that only grows with the press: no darkening dip (glass and card tiles).
    pub fn eased_tint(mut self, amount: f32) -> Self {
        self.press_dip = false;
        self.pointer_tint(amount)
    }

    /// Natural width of a labeled toolbar icon, including equal side insets.
    pub fn toolbar_icon_width(text: &mut Text, label: &str) -> i32 {
        TOOL_ICON + CAPTION_GAP + caption_width(text, label, Scale::ONE) + 2 * CAPTION_INSET
    }

    /// Flat toolbar action with a regular-weight caption.
    pub fn toolbar_caption(area: Rect, label: &'a str) -> Self {
        Self {
            face: Face::ToolbarCaption { trailing: None },
            ..Self::new(area, label)
        }
    }

    /// Toolbar action with a trailing chevron and a single hit target.
    ///
    /// ```text
    /// use stilra_ui_controls::{IconKind, Rect, widgets::Button};
    /// let area = Rect::new(0, 0, 110, 30);
    /// let options = Button::toolbar_trigger(area, "Options", IconKind::ChevronUp, 3);
    /// assert_eq!(options.bounds(), area);
    /// ```
    pub fn toolbar_trigger(area: Rect, label: &'a str, chevron: IconKind, slot: usize) -> Self {
        Self {
            face: Face::ToolbarCaption {
                trailing: Some((chevron, slot)),
            },
            ..Self::toolbar_caption(area, label)
        }
    }

    /// Flat toolbar icon with an optional caption and split action.
    pub fn toolbar_icon(area: Rect, icon: IconKind, slot: usize) -> Self {
        Self {
            face: Face::ToolbarIcon {
                icon,
                slot,
                split: None,
            },
            ..Self::new(area, "")
        }
    }

    /// Add a square chevron segment with its own interaction state.
    pub fn split(mut self, state: State) -> Self {
        if let Face::ToolbarIcon { split, .. } = &mut self.face {
            *split = Some(state);
        }

        self
    }

    /// Set interpolated pointer tints for the primary and split hit areas.
    pub fn toolbar_feedback(mut self, main: f32, split: f32) -> Self {
        self.toolbar_feedback = Some([main, split]);
        self
    }

    /// Compact palette action with a ring for the selected swatch.
    pub fn swatch(area: Rect, color: Rgba) -> Self {
        Self {
            face: Face::Swatch(color),
            ..Self::flat_tile(area)
        }
    }

    /// Paint a regular-weight toolbar action, using a subdued fill for the primary action.
    pub(super) fn paint_toolbar_caption(
        &self,
        brush: &mut Brush,
        state: State,
        trailing: Option<(IconKind, usize)>,
    ) {
        let area = self.rect;
        let primary = self.kind == Kind::Primary;
        let theme = brush.theme;

        let (fill, ink) = match (primary, state.disabled, state.selected) {
            (_, true, _) => (theme.off, theme.text3),
            (true, _, _) => (theme.soft, theme.accent_text),
            (false, _, true) => (theme.hover, theme.text1),
            _ => (theme.card, theme.text1),
        };

        brush.painter.fill(area, 10, fill);

        if let Some(tints) = self.toolbar_feedback {
            if !state.disabled {
                brush.tint(area, 10, theme.hover, tints[0]);
            }
        } else if (state.hover || state.pressed) && !state.disabled {
            brush.painter.hover(area, 10, theme);
        }

        if state.focus {
            brush.painter.focus_ring_gap(area, 10, 0, theme);
        }

        if let Some((chevron, slot)) = trailing {
            let glyph = area.place(14, 14, 1., 0.5).offset(-8, 0);
            let label = Rect::from_edges(area.x + 8, area.y, glyph.x - 7, area.bottom());

            brush.label_left(self.label, BUTTON, label, ink);
            brush.painter.glyph(slot, chevron, glyph, 14, ink);
        } else {
            brush.caption(self.label, BUTTON, area.offset(-1, -1), ink);
        }
    }

    fn parts(&self, split: bool) -> (Rect, Option<Rect>) {
        let area = self.rect;

        if split {
            let width = area.height.min(area.width);
            let tail = Rect::new(area.right() - width, area.y, width, area.height);
            (
                Rect::from_edges(area.x, area.y, tail.x, area.bottom()),
                Some(tail),
            )
        } else {
            (area, None)
        }
    }

    pub(super) fn paint_toolbar_icon(
        &self,
        brush: &mut Brush,
        state: State,
        icon: IconKind,
        slot: usize,
        split_state: Option<State>,
    ) {
        let (body, split) = self.parts(split_state.is_some());
        let theme = brush.theme;

        let quiet = self.role() == Kind::Secondary;

        let ink = if state.disabled {
            theme.text3
        } else if !quiet && (state.selected || split.is_some()) {
            theme.accent_text
        } else {
            theme.text1
        };
        let radius = 7;

        if split.is_some() || state.selected {
            let fill = if state.disabled && !state.selected {
                theme.popover
            } else if quiet {
                theme.popover.lerp(theme.text1, 0.08)
            } else {
                theme
                    .popover
                    .lerp(theme.accent, if split.is_some() { 0.18 } else { 0.13 })
            };
            brush.painter.fill(self.rect, radius, fill);
        }

        let tile = Button::tile(body, Rgba::default())
            .radius(radius)
            .focus_gap(0);
        tile.paint_toolbar_feedback(brush, state, self.toolbar_feedback.map(|tints| tints[0]));
        tile.focus(brush, state);

        let icon_bounds = if self.label.is_empty() {
            body
        } else {
            let scale = brush.painter.scale();
            let width = caption_width(brush.text, self.label, scale);
            // The vector icon leaves more unused space at its outer edge than the caption.
            let content = TOOL_ICON + CAPTION_GAP + width;
            let left = body.x + (body.width - content) / 2 - OPTICAL_SHIFT;
            let caption = Rect::new(left + TOOL_ICON + CAPTION_GAP, body.y, width, body.height);
            brush.caption(self.label, CAPTION, caption, ink);
            Rect::new(left, body.y, TOOL_ICON, body.height)
        };
        brush.painter.glyph(slot, icon, icon_bounds, TOOL_ICON, ink);

        if let (Some(tail), Some(split_state)) = (split, split_state) {
            let tile = Button::tile(tail, Rgba::default())
                .radius(radius)
                .focus_gap(0);
            tile.paint_toolbar_feedback(
                brush,
                split_state,
                self.toolbar_feedback.map(|tints| tints[1]),
            );
            tile.focus(brush, split_state);
            Self::toolbar_divider(brush, tail.x, tail);

            let arrow_ink = if split_state.disabled {
                theme.text3
            } else {
                ink
            };
            brush
                .painter
                .glyph(slot + 1, IconKind::ChevronDown, tail, 14, arrow_ink);
        }
    }

    fn paint_toolbar_feedback(&self, brush: &mut Brush, state: State, amount: Option<f32>) {
        if state.disabled {
            return;
        }

        if let Some(amount) = amount {
            brush.tint(self.rect, self.radius, brush.theme.hover, amount);
        } else {
            self.hover(brush, state);
        }
    }

    /// Center a short group divider at the supplied boundary.
    pub fn toolbar_divider(brush: &mut Brush, x: i32, row: Rect) {
        let height = 18.min(row.height);
        let rect = Rect::new(x, row.y + (row.height - height) / 2, 1, height);
        brush.painter.fill(rect, 0, brush.theme.border);
    }

    /// Paint a flat palette action, with a ring for the current choice.
    pub(super) fn paint_swatch(&self, brush: &mut Brush, color: Rgba, state: State) {
        let area = self.rect;
        self.paint_toolbar_feedback(brush, state, self.toolbar_feedback.map(|tints| tints[0]));
        self.focus(brush, state);
        let size = 14.min(area.width).min(area.height);
        let chip = Rect::new(
            area.x + (area.width - size) / 2,
            area.y + (area.height - size) / 2,
            size,
            size,
        );

        if state.selected {
            brush.painter.ring(chip, size / 2, 1, color);
            brush.painter.fill(chip.inset(3), size / 2, color);
        } else {
            brush.painter.fill(chip, size / 2, color);
        }
    }
}
