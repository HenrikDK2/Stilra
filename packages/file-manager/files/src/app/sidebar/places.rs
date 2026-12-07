use std::path::Path;

use files_ops::places::Place;
use stilra_app::ui::{
    Brush, IconKind, Rect,
    interact::State,
    widgets::{Button, Kind, SectionList},
};

pub(super) fn paint(
    brush: &mut Brush,
    area: Rect,
    place: &Place,
    current: &Path,
    state: State,
    (tint, empty_tint): (f32, f32),
) {
    let empty = place.trash_count.is_some_and(|count| count > 0);
    SectionList::<3>::paint_icon_link(
        brush,
        area,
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
        &place.name,
        link_state(place, current),
        (if empty { 68 } else { 0 }, tint),
    );

    if empty {
        let mut fill = brush.theme.card;
        fill.alpha = fill.alpha.max(40);
        Button::new(empty_button(area), "Empty")
            .kind(Kind::Plain)
            .fill(fill)
            .radius(8)
            .focus_gap(0)
            .pointer_tint(empty_tint)
            .paint(
                brush,
                State {
                    focus: state.focus,
                    ..State::default()
                },
            );
    }
}

pub(super) fn empty_button(row: Rect) -> Rect {
    Rect::new(row.right() - 72, row.y + 2, 64, 28)
}

pub(super) fn link_state(place: &Place, current: &Path) -> State {
    State {
        selected: place.path == current,
        disabled: !place.available,
        ..State::default()
    }
}
