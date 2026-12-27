use crate::{Brush, Rect, text::Style, widgets::Badge};

/// Compact live-status control with a dot, caption and count.
///
/// ```ignore
/// StatusChip::new(area, "LIVE", 2).expanded(true).paint(brush);
/// ```
pub struct StatusChip<'a> {
    area: Rect,
    label: &'a str,
    count: u16,
    expanded: bool,
}

impl<'a> StatusChip<'a> {
    pub fn new(area: Rect, label: &'a str, count: u16) -> Self {
        Self {
            area,
            label,
            count,
            expanded: false,
        }
    }

    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = expanded;

        self
    }

    pub fn paint(self, brush: &mut Brush) {
        const SIZE: i32 = 15;
        const LABEL: Style = Style::mono(10).with_weight(600);

        let area = self.area;
        let ink = brush.theme.on_rec;
        let dot = Rect::new(area.center().0 - 5, area.y + 9, 10, 10);
        let caption = Rect::new(area.x, area.y + 24, area.width, 14);
        let count = Rect::new(area.right() - SIZE - 3, area.y + 2, SIZE, SIZE);

        Badge::dot(brush.painter, dot, ink);
        brush.label(self.label, LABEL, caption, ink);
        Badge::new(count, &self.count.to_string())
            .style(LABEL)
            .paint(brush);

        if self.expanded {
            brush.painter.ring(area, 16, 1, ink);
        }
    }
}
