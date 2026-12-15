//! What part of the picture the stage shows, and how that changes.
//!
//! Scales are buffer pixels per picture pixel, so 1.0 is 100% at every output
//! scale. Fit never enlarges and is the minimum. A placement names the picture
//! point at the stage centre; stage sizes and offsets are buffer pixels too.

/// Largest zoom, 800%.
pub(super) const MAX: f64 = 8.0;
/// Zoom factor of one key press or wheel notch.
pub(super) const STEP: f64 = 1.25;
/// Scales within this ratio of fit count as fit.
const EPSILON: f64 = 0.005;

/// A scale and the picture point at the stage centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Place {
    pub scale: f64,
    pub cx: f64,
    pub cy: f64,
}

/// The stage and picture sizes a placement is resolved against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Geometry {
    pub stage: (f64, f64),
    pub picture: (f64, f64),
}

impl Geometry {
    pub fn fit(self) -> f64 {
        if self.picture.0 <= 0.0 || self.picture.1 <= 0.0 {
            return 1.0;
        }

        (self.stage.0 / self.picture.0)
            .min(self.stage.1 / self.picture.1)
            .min(1.0)
    }

    pub fn fitted(self) -> Place {
        Place {
            scale: self.fit(),
            cx: self.picture.0 / 2.0,
            cy: self.picture.1 / 2.0,
        }
    }

    /// The scale 100% selects, or twice as much when the picture already shows at 100%.
    pub fn actual(self) -> f64 {
        if self.fit() >= 1.0 - EPSILON {
            2.0
        } else {
            1.0
        }
    }

    /// Whether `place` shows the picture larger than the stage on either axis.
    pub fn overflows(self, place: Place) -> bool {
        self.picture.0 * place.scale > self.stage.0 + 0.5
            || self.picture.1 * place.scale > self.stage.1 + 0.5
    }

    /// Keep the stage inside the picture, and centre an axis the picture does not fill.
    /// An empty stage fits at scale 0, which places nothing off centre.
    pub fn clamp(self, place: Place) -> Place {
        let axis = |centre: f64, stage: f64, picture: f64| {
            let half = stage / 2.0 / place.scale;

            if place.scale <= 0.0 || picture <= stage / place.scale {
                picture / 2.0
            } else {
                centre.clamp(half, picture - half)
            }
        };

        Place {
            scale: place.scale,
            cx: axis(place.cx, self.stage.0, self.picture.0),
            cy: axis(place.cy, self.stage.1, self.picture.1),
        }
    }

    /// Zoom `from` to `scale` keeping the picture point under `anchor` (a stage offset
    /// from its centre) fixed. `None` means fit.
    pub fn zoomed(self, from: Place, scale: f64, anchor: (f64, f64)) -> Option<Place> {
        let scale = scale.min(MAX);

        if scale <= self.fit() * (1.0 + EPSILON) {
            return None;
        }

        let point = if from.scale > 0.0 {
            (
                from.cx + anchor.0 / from.scale,
                from.cy + anchor.1 / from.scale,
            )
        } else {
            (self.picture.0 / 2.0, self.picture.1 / 2.0)
        };

        Some(self.clamp(Place {
            scale,
            cx: point.0 - anchor.0 / scale,
            cy: point.1 - anchor.1 / scale,
        }))
    }
}

/// A running change from one placement to the target.
#[derive(Clone, Copy)]
struct Glide {
    from: Place,
    start: u64,
}

/// Zoom state of the settled picture: fit or an explicit placement, with a brief glide.
pub(super) struct Zoom {
    /// `None` is fit.
    target: Option<Place>,
    glide: Option<Glide>,
    /// Nanoseconds a glide takes; zero jumps.
    duration: u64,
}

impl Zoom {
    pub fn new(duration: u64) -> Self {
        Self {
            target: None,
            glide: None,
            duration,
        }
    }

    /// The placement zoom is heading to; `None` is fit.
    pub fn target(&self) -> Option<Place> {
        self.target
    }

    pub fn zoomed(&self) -> bool {
        self.target.is_some()
    }

    pub fn reset(&mut self) {
        self.target = None;
        self.glide = None;
    }

    pub fn gliding(&self) -> bool {
        self.glide.is_some()
    }

    fn progress(&self, glide: Glide, now: u64) -> f64 {
        let t = (now.saturating_sub(glide.start) as f64 / self.duration.max(1) as f64).min(1.0);

        1.0 - (1.0 - t).powi(3)
    }

    /// Where the target lands in `geometry`.
    pub fn settled(&self, geometry: Geometry) -> Place {
        self.target
            .map_or_else(|| geometry.fitted(), |place| geometry.clamp(place))
    }

    /// What is on screen at `now`.
    pub fn place(&self, geometry: Geometry, now: u64) -> Place {
        let to = self.settled(geometry);
        let Some(glide) = self.glide else {
            return to;
        };
        let from = geometry.clamp(glide.from);
        let e = self.progress(glide, now);

        // Geometric between visible scales; an empty stage's fit is 0.
        let scale = if from.scale > 0.0 && to.scale > 0.0 {
            from.scale * (to.scale / from.scale).powf(e)
        } else {
            from.scale + (to.scale - from.scale) * e
        };

        Place {
            scale,
            cx: from.cx + (to.cx - from.cx) * e,
            cy: from.cy + (to.cy - from.cy) * e,
        }
    }

    /// Finish a glide that has run its course.
    pub fn advance(&mut self, now: u64) {
        if self
            .glide
            .is_some_and(|glide| now.saturating_sub(glide.start) >= self.duration)
        {
            self.glide = None;
        }
    }

    /// Stop gliding at the target, before a direct manipulation.
    pub fn settle(&mut self) {
        self.glide = None;
    }

    /// Set the target to `place` (`None` is fit), gliding from what is shown now.
    pub fn go(&mut self, geometry: Geometry, now: u64, place: Option<Place>, glide: bool) {
        let from = self.place(geometry, now);
        self.target = place;
        self.glide = (glide && self.duration > 0).then_some(Glide { from, start: now });
    }

    /// Zoom by `factor` about `anchor` (offset from the stage centre). The factor
    /// applies to the target, so quick repeats compound while a glide runs.
    pub fn by(&mut self, geometry: Geometry, now: u64, factor: f64, anchor: (f64, f64)) {
        let from = self.place(geometry, now);
        let scale = self.settled(geometry).scale * factor;
        let place = geometry.zoomed(from, scale, anchor);

        self.go(geometry, now, place, true);
    }

    /// Zoom to `scale` about `anchor`, following a pinch without gliding.
    pub fn to(&mut self, geometry: Geometry, now: u64, scale: f64, anchor: (f64, f64)) {
        let from = self.place(geometry, now);
        let place = geometry.zoomed(from, scale, anchor);

        self.go(geometry, now, place, false);
    }

    /// Toggle between fit and the 100% scale about `anchor`.
    pub fn toggle(&mut self, geometry: Geometry, now: u64, anchor: (f64, f64)) {
        if self.zoomed() {
            self.go(geometry, now, None, true);
        } else {
            let from = geometry.fitted();
            let place = geometry.zoomed(from, geometry.actual(), anchor);

            self.go(geometry, now, place, true);
        }
    }

    /// Show 100% about the stage centre, or fit when that is no larger.
    pub fn actual_size(&mut self, geometry: Geometry, now: u64) {
        let from = self.place(geometry, now);
        let place = geometry.zoomed(from, 1.0, (0.0, 0.0));

        self.go(geometry, now, place, true);
    }

    /// Move the target by `delta` stage pixels, as a drag does.
    pub fn drag(&mut self, geometry: Geometry, delta: (f64, f64)) {
        self.settle();

        if let Some(place) = self.target {
            let place = geometry.clamp(place);

            self.target = Some(geometry.clamp(Place {
                cx: place.cx - delta.0 / place.scale,
                cy: place.cy - delta.1 / place.scale,
                ..place
            }));
        }
    }

    /// Set the picture point at the stage centre, from a settled scroll position.
    pub fn centre(&mut self, cx: f64, cy: f64) {
        if let Some(place) = &mut self.target {
            place.cx = cx;
            place.cy = cy;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GEOMETRY: Geometry = Geometry {
        stage: (400.0, 300.0),
        picture: (1600.0, 1200.0),
    };

    #[test]
    fn fit_never_enlarges() {
        assert_eq!(GEOMETRY.fit(), 0.25);
        let small = Geometry {
            picture: (40.0, 30.0),
            ..GEOMETRY
        };
        assert_eq!(small.fit(), 1.0);
        assert_eq!(small.actual(), 2.0);
        assert_eq!(GEOMETRY.actual(), 1.0);
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let anchor = (100.0, -50.0);
        let from = GEOMETRY.fitted();
        let place = GEOMETRY.zoomed(from, 1.0, anchor).expect("zoomed");
        let before = (
            from.cx + anchor.0 / from.scale,
            from.cy + anchor.1 / from.scale,
        );
        let after = (
            place.cx + anchor.0 / place.scale,
            place.cy + anchor.1 / place.scale,
        );

        assert!((before.0 - after.0).abs() < 1e-9 && (before.1 - after.1).abs() < 1e-9);
    }

    #[test]
    fn zoom_is_bounded_by_fit_and_the_maximum() {
        let from = GEOMETRY.fitted();

        assert_eq!(GEOMETRY.zoomed(from, 0.1, (0.0, 0.0)), None);
        assert_eq!(GEOMETRY.zoomed(from, 0.2501, (0.0, 0.0)), None);
        assert_eq!(GEOMETRY.zoomed(from, 50.0, (0.0, 0.0)).unwrap().scale, MAX);
    }

    #[test]
    fn panning_stops_at_the_picture_edges_and_centres_a_short_axis() {
        let place = Place {
            scale: 1.0,
            cx: -500.0,
            cy: 9000.0,
        };
        let clamped = GEOMETRY.clamp(place);

        assert_eq!((clamped.cx, clamped.cy), (200.0, 1050.0));

        let wide = Geometry {
            picture: (200.0, 1200.0),
            ..GEOMETRY
        };

        assert_eq!(wide.clamp(place).cx, 100.0);
    }

    #[test]
    fn a_glide_runs_between_placements_and_ends() {
        let mut zoom = Zoom::new(100);
        zoom.toggle(GEOMETRY, 0, (0.0, 0.0));

        assert!(zoom.gliding() && zoom.zoomed());
        assert_eq!(zoom.place(GEOMETRY, 0).scale, 0.25);
        let middle = zoom.place(GEOMETRY, 50).scale;
        assert!(middle > 0.25 && middle < 1.0);
        zoom.advance(100);
        assert!(!zoom.gliding());
        assert_eq!(zoom.place(GEOMETRY, 100).scale, 1.0);
        zoom.toggle(GEOMETRY, 100, (0.0, 0.0));
        assert!(!zoom.zoomed());
    }

    #[test]
    fn quick_repeats_compound_on_the_target_not_the_glide() {
        let mut zoom = Zoom::new(100);
        zoom.by(GEOMETRY, 0, STEP, (0.0, 0.0));
        zoom.by(GEOMETRY, 10, STEP, (0.0, 0.0));

        assert!((zoom.settled(GEOMETRY).scale - 0.25 * STEP * STEP).abs() < 1e-9);
    }

    #[test]
    fn no_duration_jumps() {
        let mut zoom = Zoom::new(0);
        zoom.toggle(GEOMETRY, 0, (0.0, 0.0));

        assert!(!zoom.gliding());
        assert_eq!(zoom.place(GEOMETRY, 0).scale, 1.0);
    }

    #[test]
    fn a_stage_with_no_width_never_panics() {
        let empty = Geometry {
            stage: (0.0, 300.0),
            ..GEOMETRY
        };
        let mut zoom = Zoom::new(100);
        zoom.by(empty, 0, STEP, (0.0, 0.0));
        zoom.toggle(empty, 10, (0.0, 0.0));
        let place = zoom.place(empty, 50);

        assert!(place.cx.is_finite() && place.cy.is_finite());
    }

    #[test]
    fn dragging_moves_the_picture_with_the_pointer() {
        let mut zoom = Zoom::new(0);
        zoom.toggle(GEOMETRY, 0, (0.0, 0.0));
        zoom.drag(GEOMETRY, (50.0, -20.0));
        let place = zoom.place(GEOMETRY, 0);

        assert_eq!((place.cx, place.cy), (750.0, 620.0));
    }
}
