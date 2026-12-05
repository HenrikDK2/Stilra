use std::path::Path;

use files_ops::places::Place;
use stilra_app::ui::{Brush, Rect, widgets::SectionList};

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
    SectionList::<3>::paint_link(
        brush,
        area,
        [icon, &place.name],
        place.path == current,
        place.available,
    );
}
