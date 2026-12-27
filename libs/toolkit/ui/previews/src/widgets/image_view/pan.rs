//! Moving a zoomed picture: drag, wheel and touchpad scroll with fling.

use super::{
    ImageSource, ImageView,
    zoom::{Geometry, Zoom},
};
use crate::scroll::{AxisFrame, Feed, Scroller, Tuning};

struct ScrollAxes {
    horizontal: AxisFrame,
    vertical: AxisFrame,
}

/// Two scroll axes over the zoomed picture, in logical stage pixels from its
/// top-left, so wheel and touchpad distances match the rest of the desktop.
#[derive(Default)]
pub(super) struct Pan {
    x: Scroller,
    y: Scroller,
    feed: (Feed, Feed),
    /// The logical geometry and scale the scrollers' offsets are measured in.
    basis: Option<(Geometry, f64)>,
    /// The last pointer position of a drag.
    pub drag: Option<(f64, f64)>,
}

impl Pan {
    pub fn set_tuning(&mut self, animate: bool) {
        let tuning = if animate {
            Tuning::default()
        } else {
            Tuning::reduced()
        };
        self.x.set_tuning(tuning);
        self.y.set_tuning(tuning);
    }

    pub fn animating(&self) -> bool {
        self.x.animating() || self.y.animating()
    }

    /// Stop any glide where it is.
    pub fn halt(&mut self) {
        for axis in [&mut self.x, &mut self.y] {
            axis.jump(axis.position());
        }
    }

    /// Measure the scrollers against what `zoom` shows now; a glide in progress keeps going.
    /// `geometry` is in buffer pixels, `factor` buffer pixels per logical pixel.
    fn adopt(&mut self, zoom: &Zoom, geometry: Geometry, factor: f64) {
        let mut place = zoom.settled(geometry);
        place.scale /= factor;
        let geometry = Geometry {
            stage: (geometry.stage.0 / factor, geometry.stage.1 / factor),
            ..geometry
        };
        let range = |picture: f64, stage: f64| (picture * place.scale - stage).max(0.0);
        let offset = |centre: f64, stage: f64| centre * place.scale - stage / 2.0;

        self.x
            .set_range(range(geometry.picture.0, geometry.stage.0));
        self.y
            .set_range(range(geometry.picture.1, geometry.stage.1));

        if self.basis != Some((geometry, place.scale)) || !self.animating() {
            self.x.jump(offset(place.cx, geometry.stage.0));
            self.y.jump(offset(place.cy, geometry.stage.1));
        }

        self.basis = Some((geometry, place.scale));
    }

    /// Publish the scroll position as the picture point at the stage centre.
    fn publish(&self, zoom: &mut Zoom) {
        if let Some((geometry, scale)) = self.basis {
            let centre = |position: f64, stage: f64| (position + stage / 2.0) / scale;

            zoom.centre(
                centre(self.x.position(), geometry.stage.0),
                centre(self.y.position(), geometry.stage.1),
            );
        }
    }

    fn scroll(
        &mut self,
        zoom: &mut Zoom,
        geometry: Geometry,
        factor: f64,
        axes: ScrollAxes,
        now: u64,
    ) {
        zoom.settle();
        self.adopt(zoom, geometry, factor);
        self.feed.0.apply(&mut self.x, axes.horizontal, now);
        self.feed.1.apply(&mut self.y, axes.vertical, now);
        self.publish(zoom);
    }

    pub fn tick(&mut self, zoom: &mut Zoom, now: u64) {
        if self.animating() {
            self.x.tick(now);
            self.y.tick(now);
            self.publish(zoom);
        }
    }
}

impl ImageView {
    /// Zoomed wheel and touchpad scrolling pan the picture.
    pub(super) fn pan_scroll(
        &mut self,
        geometry: Geometry,
        axes: (AxisFrame, AxisFrame),
        source: &impl ImageSource,
    ) {
        self.pan.set_tuning(self.settings.zoom != 0);
        let now = source.now();
        let factor = self.factor();
        let axes = ScrollAxes {
            horizontal: axes.0,
            vertical: axes.1,
        };

        self.pan.scroll(&mut self.zoom, geometry, factor, axes, now);
    }
}
