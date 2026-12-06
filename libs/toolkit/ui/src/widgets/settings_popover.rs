use super::{Brush, Dropdown, Toggle};
use crate::{IconKind, Rect, interact::State, text::Style};

/// Compact settings rows anchored to a toolbar control.
/// ```
/// use stilra_ui::{Rect, widgets::SettingsPopover};
/// let popup = SettingsPopover::new(Rect::new(200, 300, 70, 34), Rect::new(0, 0, 600, 400), 3);
/// assert_eq!(popup.area().bottom(), 286);
/// ```
#[derive(Clone, Copy)]
pub struct SettingsPopover {
    area: Rect,
}

impl SettingsPopover {
    const ROW: i32 = 31;
    const PAD: i32 = 7;

    pub fn new(anchor: Rect, bounds: Rect, count: i32) -> Self {
        let width = 254.min(bounds.width);
        let height = count * Self::ROW + 2 * Self::PAD;
        let x = (anchor.center().0 - width / 2).clamp(bounds.x, bounds.right() - width);
        let y = (anchor.y - 14 - height).max(bounds.y);

        Self {
            area: Rect::new(x, y, width, height),
        }
    }

    pub fn area(self) -> Rect {
        self.area
    }

    pub fn row(self, index: i32) -> Rect {
        Rect::new(
            self.area.x + Self::PAD,
            self.area.y + Self::PAD + index * Self::ROW,
            self.area.width - 2 * Self::PAD,
            Self::ROW,
        )
    }

    pub fn dropdown(self, index: i32, count: usize, bounds: Rect) -> Dropdown {
        Dropdown::new(self.field(self.row(index)), count).in_menu(bounds)
    }

    pub fn paint(self, brush: &mut Brush) {
        brush.popover(self.area, 11, false);
    }

    pub fn label(self, brush: &mut Brush, index: i32, label: &str, state: State) {
        let row = self.row(index);
        let theme = brush.theme;

        if state.hover {
            brush.painter.fill(row, 7, theme.card);
        }

        if state.focus {
            brush.painter.focus_ring_gap(row, 7, 0, theme);
        }

        let label_area = Rect::from_edges(row.x + 14, row.y, self.field(row).x, row.bottom());
        brush.label_left(label, Style::new(13, 400), label_area, theme.text1);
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
        let icon = field.place(14, 14, 0., 0.5).offset(-20, 0);
        let arrow = field.place(14, 14, 1., 0.5).offset(-7, 0);
        let text = Rect::from_edges(icon.right() + 8, field.y, arrow.x - 7, field.bottom());
        brush
            .painter
            .glyph(3, IconKind::Folder, icon, 14, theme.text2);
        brush
            .painter
            .glyph(4, IconKind::ChevronRight, arrow, 14, theme.text2);
        brush.label_right(name, Style::new(13, 400), text, theme.text2);
    }

    fn field(self, row: Rect) -> Rect {
        let width = (row.width * 9 / 20).min(108);
        row.place(width, 24, 1., 0.5).offset(-3, 0)
    }
}
