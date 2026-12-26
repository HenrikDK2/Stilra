use super::{Brush, Dropdown, Toggle};
use crate::{IconKind, Rect, interact::State, text::Style};

/// Compact settings rows anchored to a toolbar control.
/// ```text
/// use stilra_ui_lists::{Rect, widgets::SettingsPopover};
/// let popup = SettingsPopover::new(Rect::new(200, 300, 70, 34), Rect::new(0, 0, 600, 400), 3);
/// assert_eq!(popup.area().bottom(), 286);
/// ```
#[derive(Clone, Copy)]
pub struct SettingsPopover {
    area: Rect,
    label_inset: i32,
    row_feedback: Option<f32>,
}

impl SettingsPopover {
    const ROW: i32 = 31;
    const PAD: i32 = 7;

    pub fn new(anchor: Rect, bounds: Rect, count: i32) -> Self {
        Self::sized(anchor, bounds, count, 254, false, 14)
    }

    /// Align an upward popover with the leading edge of its trigger.
    pub fn leading(anchor: Rect, bounds: Rect, count: i32, width: i32) -> Self {
        Self::sized(anchor, bounds, count, width, true, 8)
    }

    fn sized(anchor: Rect, bounds: Rect, count: i32, width: i32, leading: bool, gap: i32) -> Self {
        let width = width.min(bounds.width);
        let height = count * Self::ROW + 2 * Self::PAD;

        let x = if leading {
            anchor.x
        } else {
            anchor.center().0 - width / 2
        };
        let x = x.clamp(bounds.x, bounds.right() - width);
        let y = (anchor.y - gap - height).max(bounds.y);

        Self {
            area: Rect::new(x, y, width, height),
            label_inset: Self::PAD + 14,
            row_feedback: None,
        }
    }

    /// Align row labels with content inset by the same amount from the trigger edge.
    /// Panel over a fixed area for callers laying out their own rows.
    pub fn panel(area: Rect) -> Self {
        Self {
            area,
            label_inset: Self::PAD + 14,
            row_feedback: None,
        }
    }

    pub fn label_inset(mut self, inset: i32) -> Self {
        self.label_inset = inset.max(4);
        self
    }

    pub fn area(self) -> Rect {
        self.area
    }

    /// Apply interpolated pointer feedback to the next row painted from this popover.
    pub fn row_feedback(mut self, amount: f32) -> Self {
        self.row_feedback = Some(amount);
        self
    }

    pub fn row(self, index: i32) -> Rect {
        let horizontal_pad = Self::PAD.min(self.label_inset / 2);
        Rect::new(
            self.area.x + horizontal_pad,
            self.area.y + Self::PAD + index * Self::ROW,
            self.area.width - 2 * horizontal_pad,
            Self::ROW,
        )
    }

    pub fn dropdown(self, index: i32, count: usize, bounds: Rect) -> Dropdown {
        Dropdown::new(self.field(self.row(index)), count).in_menu(bounds)
    }

    /// Wider dropdown for values that need more room than the default field.
    pub fn wide_dropdown(self, index: i32, count: usize, bounds: Rect) -> Dropdown {
        let row = self.row(index);
        let field = row.place((row.width / 2).min(144), 24, 1., 0.5);
        let field = self.inset_field(row, field);

        Dropdown::new(field, count).in_menu(bounds)
    }

    pub fn paint(self, brush: &mut Brush) {
        brush.popover(self.area, 11, false);
    }

    pub fn label(self, brush: &mut Brush, index: i32, label: &str, state: State) {
        let row = self.row(index);
        let theme = brush.theme;

        if !state.disabled {
            let amount = self
                .row_feedback
                .unwrap_or(if state.hover { 1.0 } else { 0.0 });
            brush.tint(row, 7, theme.card, amount);
        }

        if state.focus && !state.disabled {
            brush.painter.focus_ring_gap(row, 7, 0, theme);
        }

        let label_area = Rect::from_edges(
            self.area.x + self.label_inset,
            row.y,
            self.field(row).x,
            row.bottom(),
        );

        let color = if state.disabled {
            theme.text2
        } else {
            theme.text1
        };
        brush.label_left(label, Style::new(13, 400), label_area, color);
    }

    pub fn switch(self, brush: &mut Brush, index: i32, label: &str, on: bool, state: State) {
        self.label(brush, index, label, state);
        let field = self.field(self.row(index)).inset(7);
        Toggle::new(field, on).paint(brush, State::default());
    }

    pub fn folder(self, brush: &mut Brush, index: i32, label: &str, name: &str, state: State) {
        self.label(brush, index, label, state);
        let field = self.field(self.row(index));
        let theme = brush.theme;
        let icon = field.place(14, 14, 0., 0.5).offset(-24, 0);
        let arrow = field.place(14, 14, 1., 0.5).offset(-7, 0);
        let text = Rect::from_edges(icon.right() + 4, field.y, arrow.x - 4, field.bottom());
        brush
            .painter
            .glyph(3, IconKind::Folder, icon, 14, theme.text2);
        if !state.disabled {
            brush
                .painter
                .glyph(4, IconKind::ChevronRight, arrow, 14, theme.text2);
        }

        brush.label_right(name, Style::new(13, 400), text, theme.text2);
    }

    fn field(self, row: Rect) -> Rect {
        let width = (row.width * 9 / 20).min(108);
        self.inset_field(row, row.place(width, 24, 1., 0.5))
    }

    fn inset_field(self, row: Rect, field: Rect) -> Rect {
        field.offset(-(Self::PAD + 3 - (row.x - self.area.x)), 0)
    }
}
