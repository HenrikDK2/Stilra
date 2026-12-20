use stilra_ui::{Rect, RegionSelection};
use stilra_wlclient::still::Still;

use super::annotations::{Annotations, Point};

pub(super) struct Selection {
    pub output: u32,
    pub crop: RegionSelection,
    pub window: Option<(Rect, std::sync::Arc<Still>)>,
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

    pub fn window(output: u32, area: Rect, still: Still) -> Self {
        let mut selection = Self::new(output, area);
        selection.crop.set(area);
        selection.window = Some((area, std::sync::Arc::new(still)));
        selection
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
        project(point.0 - area.x, area.width, still.size.width)
            .min((still.size.width as i32).saturating_sub(1).max(0)),
        project(point.1 - area.y, area.height, still.size.height)
            .min((still.size.height as i32).saturating_sub(1).max(0)),
    )
}

pub(super) fn logical_rect(rect: Rect, area: Rect, still: &Still) -> Rect {
    let x = |p| area.x + project(p, still.size.width as i32, area.width.max(0) as u32);
    let y = |p| area.y + project(p, still.size.height as i32, area.height.max(0) as u32);

    Rect::from_edges(x(rect.x), y(rect.y), x(rect.right()), y(rect.bottom()))
}

fn project(value: i32, extent: i32, pixels: u32) -> i32 {
    let max_extent = extent.max(0);
    let value = i64::from(value.clamp(0, max_extent));
    let extent = i64::from(max_extent.max(1));

    ((value * i64::from(pixels) + extent / 2) / extent) as i32
}

#[cfg(test)]
mod tests {
    use super::project;

    #[test]
    fn project_handles_zero_and_negative_extent_without_panicking() {
        assert_eq!(project(10, 0, 1920), 0);
        assert_eq!(project(10, -5, 1920), 0);
        assert_eq!(project(50, 100, 200), 100);
    }
}

#[test]
fn window_crop_stays_inside_its_source() {
    let area = Rect::new(40, 30, 120, 70);
    let mut selection = Selection::window(
        1,
        area,
        Still {
            size: stilra_wlclient::Size::new(120, 70),
            pixels: vec![],
        },
    );
    for (dx, dy, resize) in [(-1, -1, false), (10, 10, true), (10, 10, false)] {
        selection.crop.nudge(dx, dy, resize);
        assert_eq!(selection.crop.rect(), Some(area));
    }
    selection.crop.nudge(-5, -5, true);
    selection.crop.nudge(30, 30, false);
    assert_eq!(selection.crop.rect(), Some(Rect::new(45, 35, 115, 65)));
}
