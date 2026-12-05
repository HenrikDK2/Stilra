use std::path::Path;

use files_ops::places::Place;
use stilra_app::ui::{Brush, IconKind, Rect, widgets::SectionList};

pub(super) fn paint(brush: &mut Brush, area: Rect, place: &Place, current: &Path) {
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
            name if name.starts_with("Trash") => IconKind::Trash,
            _ => IconKind::Folder,
        },
    );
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
