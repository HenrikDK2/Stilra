use stilra_ui::{Rect, RegionSelection};
use stilra_wlclient::{Size, still::Still};

use crate::annotations::{Annotations, Point};

pub struct Selection {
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

    #[inline]
    pub fn source<'a>(&'a self, bounds: Rect, output: &'a Still) -> (Rect, &'a Still) {
        self.window
            .as_ref()
            .map_or((bounds, output), |(area, still)| (*area, still))
    }
}

#[inline]
pub fn pixel_rect(rect: Rect, area: Rect, still: &Still) -> Rect {
    preview_rect(rect, area, still.size)
}

#[inline]
pub fn preview_rect(rect: Rect, area: Rect, size: Size) -> Rect {
    let x = |p: i32| project(p - area.x, area.width, size.width);
    let y = |p: i32| project(p - area.y, area.height, size.height);

    Rect::from_edges(x(rect.x), y(rect.y), x(rect.right()), y(rect.bottom()))
}

#[inline]
pub fn pixel_point(point: Point, area: Rect, still: &Still) -> Point {
    let endpoint = |value: i32, extent: i32, pixels: u32| {
        let last = pixels.saturating_sub(1) as i32;
        if value >= extent - 1 {
            last
        } else {
            project(value, extent, pixels).min(last)
        }
    };
    (
        endpoint(point.0 - area.x, area.width, still.size.width),
        endpoint(point.1 - area.y, area.height, still.size.height),
    )
}

#[inline]
pub fn logical_rect(rect: Rect, area: Rect, still: &Still) -> Rect {
    let x = |p| area.x + project(p, still.size.width as i32, area.width.max(0) as u32);
    let y = |p| area.y + project(p, still.size.height as i32, area.height.max(0) as u32);

    Rect::from_edges(x(rect.x), y(rect.y), x(rect.right()), y(rect.bottom()))
}

#[inline]
fn project(value: i32, extent: i32, pixels: u32) -> i32 {
    let max_extent = extent.max(0);
    let value = i64::from(value.clamp(0, max_extent));
    let extent = i64::from(max_extent.max(1));

    ((value * i64::from(pixels) + extent / 2) / extent) as i32
}

pub fn restart(current: &mut Selection, output: u32, bounds: Rect) -> Selection {
    let mut next = Selection::new(output, bounds);
    if current.output == output {
        next.window = current.window.clone();
        next.marks = std::mem::take(&mut current.marks);
    }
    std::mem::replace(current, next)
}

pub fn restore(current: &mut Selection, mut previous: Selection) {
    if current.output == previous.output {
        previous.marks = std::mem::take(&mut current.marks);
    }

    *current = previous;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::Tool;

    #[test]
    fn project_handles_zero_and_negative_extent_without_panicking() {
        assert_eq!(project(10, 0, 1920), 0);
        assert_eq!(project(10, -5, 1920), 0);
        assert_eq!(project(50, 100, 200), 100);
    }

    #[test]
    fn window_crop_stays_inside_its_source() {
        let area = Rect::new(40, 30, 120, 70);
        let mut selection = Selection::window(
            1,
            area,
            Still {
                size: Size::new(120, 70),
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

    #[test]
    fn cancelled_restart_restores_crop_and_undo_history() {
        let bounds = Rect::new(0, 0, 100, 100);
        for output in [1, 2] {
            let mut current = Selection::new(1, bounds);
            current.crop.set(bounds);
            current.confirmed = true;
            current
                .marks
                .begin(Tool::Pen, (5, 5), stilra_ui::Rgba::BLACK, 3);
            current.marks.finish(String::new());
            let previous = restart(&mut current, output, bounds);
            restore(&mut current, previous);
            assert_eq!(current.crop.rect(), Some(bounds));
            assert!(current.confirmed && !current.marks.is_empty());
            current.marks.undo();
            assert!(current.marks.is_empty() && current.marks.available().redo);
        }
    }

    #[test]
    fn preview_matches_export_at_fractional_edges() {
        let bounds = Rect::new(0, 0, 1706, 720);
        let still = Still {
            size: Size::new(2560, 1080),
            pixels: Vec::new(),
        };
        let crop = Rect::new(1500, 100, 206, 620);
        assert_eq!(
            preview_rect(crop, bounds, still.size),
            Rect::new(2251, 150, 309, 930)
        );
        assert_eq!(
            preview_rect(crop, bounds, still.size),
            pixel_rect(crop, bounds, &still)
        );
    }

    #[test]
    fn scaled_drag_reaches_last_pixel() {
        for size in [100, 125, 150, 200] {
            let still = Still {
                size: Size::new(size, size),
                pixels: Vec::new(),
            };
            let last = size as i32 - 1;
            assert_eq!(
                pixel_point((109, 119), Rect::new(10, 20, 100, 100), &still),
                (last, last)
            );
        }
    }
}
