use stilra_ui::{Rect, RegionSelection};
use stilra_wlclient::still::Still;

use super::annotations::{Annotations, Point};

pub(super) struct Selection {
    pub output: u32,
    pub crop: RegionSelection,
    pub window: Option<(Rect, Still)>,
    pub marks: Annotations,
    pub confirmed: bool,
}

impl Selection {
    pub fn new(output: u32, bounds: Rect) -> Self {
        Self {
            output,
            crop: RegionSelection::new(bounds),
            window: None,
            marks: Annotations::default(),
            confirmed: false,
        }
    }

    pub fn source<'a>(&'a self, bounds: Rect, output: &'a Still) -> (Rect, &'a Still) {
        self.window
            .as_ref()
            .map_or((bounds, output), |(area, still)| (*area, still))
    }
}

pub(super) fn pixel_rect(rect: Rect, area: Rect, still: &Still) -> Rect {
    let x = |p: i32| project(p - area.x, area.width, still.size.width);
    let y = |p: i32| project(p - area.y, area.height, still.size.height);

    Rect::from_edges(x(rect.x), y(rect.y), x(rect.right()), y(rect.bottom()))
}

pub(super) fn pixel_point(point: Point, area: Rect, still: &Still) -> Point {
    (
        project(point.0 - area.x, area.width, still.size.width).min(still.size.width as i32 - 1),
        project(point.1 - area.y, area.height, still.size.height).min(still.size.height as i32 - 1),
    )
}

pub(super) fn logical_rect(rect: Rect, area: Rect, still: &Still) -> Rect {
    let x = |p| area.x + project(p, still.size.width as i32, area.width as u32);
    let y = |p| area.y + project(p, still.size.height as i32, area.height as u32);

    Rect::from_edges(x(rect.x), y(rect.y), x(rect.right()), y(rect.bottom()))
}

fn project(value: i32, extent: i32, pixels: u32) -> i32 {
    let value = i64::from(value.clamp(0, extent));
    let extent = i64::from(extent.max(1));

    ((value * i64::from(pixels) + extent / 2) / extent) as i32
}
