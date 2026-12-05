use std::path::Path;

use files_ops::places::Place;
use stilra_app::ui::{Brush, Rect};

pub(super) fn paint(brush: &mut Brush, area: Rect, place: &Place, current: &Path) {
    super::places::paint_row(
        brush,
        area,
        place,
        current,
        if place.available { "▱" } else { "⊘" },
    );
}
