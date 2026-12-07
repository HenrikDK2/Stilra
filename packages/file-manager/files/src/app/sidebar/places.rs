use std::path::Path;

use files_ops::places::Place;
use stilra_app::ui::{
    Brush, IconKind, Rect,
    widgets::{Button, SectionList},
};

pub(super) fn paint(
    brush: &mut Brush,
    area: Rect,
    place: &Place,
    current: &Path,
    tint: &impl Fn(Rect) -> f32,
) {
    let area = if place.trash_count.is_some_and(|count| count > 0) {
        let button = empty_button(area);
        Button::new(button, "Empty")
            .radius(6)
            .pointer_tint(tint(button))
            .paint(brush, Default::default());
        Rect::new(area.x, area.y, area.width - 65, area.height)
    } else {
        area
    };
    paint_row(
        brush,
        area,
        place,
        current,
        match place.name.as_str() {
            "Home" => IconKind::Home,
            "Desktop" => IconKind::Monitor,
            "Downloads" => IconKind::Download,
            "Music" => IconKind::Headphones,
            "Pictures" => IconKind::Picture,
            "Videos" => IconKind::Play,
            _ if place.trash_count.is_some() => IconKind::Trash,
            _ => IconKind::Folder,
        },
    );
}

pub(super) fn empty_button(row: Rect) -> Rect {
    Rect::new(row.right() - 64, row.y + 3, 60, row.height - 6)
}

pub(super) fn paint_row(
    brush: &mut Brush,
    area: Rect,
    place: &Place,
    current: &Path,
    icon: IconKind,
) {
    SectionList::<3>::paint_icon_link(
        brush,
        area,
        icon,
        &place.name,
        place.path == current,
        place.available,
    );
}
