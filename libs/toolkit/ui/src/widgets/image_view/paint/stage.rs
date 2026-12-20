//! The picture stage: settled picture, transitions, zoom and status text.

use stilra_raster::Region;

use super::{ImageView, Layout};
use crate::{
    Rect,
    widgets::{Brush, Modal},
};

use super::super::{
    Frame, Heading, TransitionStyle,
    zoom::{Geometry, Place},
};

/// Where the picture lands in the stage, in buffer pixels, and which part of it.
/// `scale` is buffer pixels per picture pixel and `centre` the picture point
/// at the stage centre. A picture smaller than the stage is centred whole.
fn project(stage: Rect, size: (usize, usize), scale: f64, centre: (f64, f64)) -> (Rect, Region) {
    let axis = |start: i32, length: i32, picture: usize, centre: f64| {
        let shown = picture as f64 * scale;

        if shown <= f64::from(length) + 0.5 {
            let span = (shown.round() as i32)
                .max(i32::from(picture != 0))
                .min(length);
            return (start + (length - span) / 2, span, 0.0, picture as f64);
        }

        let offset = (centre * scale - f64::from(length) / 2.0)
            .round()
            .clamp(0.0, shown - f64::from(length));

        (start, length, offset / scale, f64::from(length) / scale)
    };
    let (x, width, region_x, region_width) = axis(stage.x, stage.width, size.0, centre.0);
    let (y, height, region_y, region_height) = axis(stage.y, stage.height, size.1, centre.1);

    (
        Rect::new(x, y, width, height),
        Region {
            x: region_x,
            y: region_y,
            width: region_width,
            height: region_height,
        },
    )
}

/// Zoom geometry of a stage already in buffer pixels.
fn geometry(stage: Rect, frame: &Frame) -> Geometry {
    Geometry {
        stage: (f64::from(stage.width), f64::from(stage.height)),
        picture: (frame.image.width as f64, frame.image.height as f64),
    }
}

impl ImageView {
    /// The settled picture's zoom geometry, in buffer pixels at the last painted scale.
    pub(in super::super) fn geometry(&self, layout: &Layout) -> Option<Geometry> {
        let stage = layout.stage.scaled(self.output());
        self.base.as_ref().map(|frame| geometry(stage, frame))
    }

    pub(super) fn paint_stage(&self, brush: &mut Brush, layout: &Layout, now: u64) {
        let stage = layout.stage;
        let outer = brush.painter.clip();
        brush.painter.set_clip(outer.intersection(stage));
        self.paint_images(brush, stage, now);
        brush.painter.set_clip(outer);

        if self.base.is_none() {
            if self.motion.is_none() {
                let label = if self.failed {
                    "This image could not be opened"
                } else {
                    "Loading image…"
                };
                brush.label(label, Modal::BODY, stage, brush.theme.text2);
            }

            return;
        }

        if self.failed {
            let area = stage.place((stage.width - 16).clamp(1, 288), 36, 0.5, 1.0);
            let (fill, border) = (brush.theme.popover, brush.theme.border);
            brush.frame(area, 8, fill, Some(border));
            brush.label(
                "This image could not be opened",
                Modal::BODY,
                area,
                brush.theme.text1,
            );
        }
    }

    /// Draw the settled picture and any incoming one inside `stage`.
    fn paint_images(&self, brush: &mut Brush, stage: Rect, now: u64) {
        let physical = stage.scaled(brush.painter.scale());
        let settled = |frame: &Frame| {
            let geometry = geometry(physical, frame);
            self.zoom.place(geometry, now)
        };
        let Some(motion) = &self.motion else {
            if let Some(frame) = &self.base {
                paint_frame(brush, stage, frame, settled(frame), 255);
            }

            return;
        };
        let incoming = motion.frame.fitted(physical);

        if self.settings.style != TransitionStyle::Slide {
            if let Some(frame) = &self.base {
                paint_frame(brush, stage, frame, settled(frame), 255);
            }

            let alpha = (motion.amount(now) * 255.0).round() as u8;
            paint_frame(brush, stage, &motion.frame, incoming, alpha);
            return;
        }

        let travelled = (motion.eased(now) * f64::from(stage.width)).round() as i32;
        let sign = if motion.heading == Heading::Next {
            1
        } else {
            -1
        };

        if let Some(frame) = &self.base {
            let outgoing = stage.offset(-sign * travelled, 0);
            paint_frame(brush, outgoing, frame, settled(frame), 255);
        }

        let entering = stage.offset(sign * (stage.width - travelled), 0);
        paint_frame(brush, entering, &motion.frame, incoming, 255);
    }
}

impl Frame {
    /// Fit in a stage given in buffer pixels.
    fn fitted(&self, stage: Rect) -> Place {
        geometry(stage, self).fitted()
    }
}

fn paint_frame(brush: &mut Brush, stage: Rect, frame: &Frame, place: Place, alpha: u8) {
    let physical = stage.scaled(brush.painter.scale());
    let size = (frame.image.width, frame.image.height);
    let (area, region) = project(physical, size, place.scale, (place.cx, place.cy));
    let mut pyramid = frame.levels.lock().unwrap();

    brush.painter.image_region(
        area,
        region,
        (size, &frame.image.pixels),
        &mut pyramid,
        alpha,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_picture_is_centred_whole() {
        let stage = Rect::new(10, 20, 100, 80);
        let (area, region) = project(stage, (24, 24), 1.0, (12.0, 12.0));

        assert_eq!(area, Rect::new(48, 48, 24, 24));
        assert_eq!((region.x, region.width), (0.0, 24.0));
    }

    #[test]
    fn a_zoomed_picture_shows_the_crop_around_its_centre() {
        let stage = Rect::new(0, 0, 200, 100);
        let (area, region) = project(stage, (1000, 1000), 2.0, (500.0, 100.0));

        assert_eq!(area, stage);
        assert_eq!((region.x, region.width), (450.0, 100.0));
        assert_eq!((region.y, region.height), (75.0, 50.0));
    }

    #[test]
    fn fitted_panoramas_keep_one_pixel_on_the_short_axis() {
        let stage = Rect::new(0, 0, 1024, 1024);
        for (size, expected) in [((4096, 1), (1024, 1)), ((1, 4096), (1, 1024))] {
            let (area, _) = project(stage, size, 0.25, (0., 0.));
            assert_eq!((area.width, area.height), expected);
        }
    }
}
