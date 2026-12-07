use super::{BUTTON, Brush, Button, Face, IconKind, Kind, Rect, Rgba, State, Style};

const CAPTION: Style = Style::new(12, 550);

impl<'a> Button<'a> {
    /// Flat toolbar action with a regular-weight caption.
    pub fn toolbar_caption(area: Rect, label: &'a str) -> Self {
        Self {
            face: Face::ToolbarCaption { trailing: None },
            ..Self::new(area, label)
        }
    }

    /// Toolbar action with a trailing chevron and a single hit target.
    ///
    /// ```
    /// use stilra_ui::{IconKind, Rect, widgets::Button};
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

        if (state.hover || state.pressed) && !state.disabled {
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

        let ink = if state.disabled {
            theme.text3
        } else if state.selected || split.is_some() {
            theme.accent_text
        } else {
            theme.text1
        };
        let radius = 7;

        if split.is_some() || state.selected {
            let fill = theme
                .popover
                .lerp(theme.accent, if split.is_some() { 0.18 } else { 0.13 });
            brush.painter.fill(self.rect, radius, fill);
        }

        let tile = Button::tile(body, Rgba::default())
            .radius(radius)
            .focus_gap(0);
        tile.hover(brush, state);
        tile.focus(brush, state);

        let icon_bounds = if self.label.is_empty() {
            body
        } else {
            let scale = brush.painter.scale();
            let width = scale.logical_ceil(brush.text.measure(self.label, CAPTION.scaled(scale)));
            let left = body.x + (body.width - (18 + 7 + width)) / 2;
            let caption = Rect::new(left + 25, body.y, width, body.height);
            brush.caption(self.label, CAPTION, caption, ink);
            Rect::new(left, body.y, 18, body.height)
        };
        brush.painter.glyph(slot, icon, icon_bounds, 18, ink);

        if let (Some(tail), Some(split_state)) = (split, split_state) {
            let tile = Button::tile(tail, Rgba::default())
                .radius(radius)
                .focus_gap(0);
            tile.hover(brush, split_state);
            tile.focus(brush, split_state);
            Self::toolbar_divider(brush, tail.x, tail);
            brush
                .painter
                .glyph(slot + 1, IconKind::ChevronDown, tail, 14, ink);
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
        self.hover(brush, state);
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
