use std::path::Path;

use files_ops::places::Place;
use stilra_app::ui::{Brush, Rect, text::Style};

pub(super) fn paint(brush: &mut Brush, area: Rect, place: &Place, current: &Path) {
    paint_row(
        brush,
        area,
        place,
        current,
        match place.name.as_str() {
            "Home" => "⌂",
            "Desktop" => "▣",
            "Downloads" => "↓",
            "Music" => "♫",
            "Pictures" => "▧",
            "Videos" => "▷",
            name if name.starts_with("Trash") => "♲",
            _ => "▱",
        },
    );
}

pub(super) fn paint_row(brush: &mut Brush, area: Rect, place: &Place, current: &Path, icon: &str) {
    let active = place.path == current;

    if active {
        brush.painter.fill(area.inset(1), 8, brush.theme.soft);
    }

    let icon_area = Rect::new(area.x + 6, area.y, 23, area.height);
    let label_area = Rect::from_edges(area.x + 34, area.y, area.right() - 6, area.bottom());

    let color = if place.available {
        brush.theme.text1
    } else {
        brush.theme.text3
    };
    brush.caption(
        icon,
        Style::new(18, 450),
        icon_area,
        if active {
            brush.theme.accent_text
        } else {
            brush.theme.text2
        },
    );
    brush.label_left(&place.name, Style::new(13, 450), label_area, color);
}
