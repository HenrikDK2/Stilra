//! Zoom and pan input: keys, Ctrl+wheel, pinch, double-click and drag.

use super::{ImageInput, ImageSource, ImageView, Layout};
use crate::{
    interact::PointerHit,
    scroll::{AxisFrame, Feed},
    widgets::image_view::zoom::{Geometry, STEP},
};

/// Two presses this close in time and place are a double-click.
const DOUBLE_NS: u64 = 400_000_000;
const DOUBLE_PX: f64 = 8.0;

impl ImageView {
    /// The stage geometry, unless nothing is shown to zoom.
    fn zoom_geometry(&self, layout: &Layout) -> Option<Geometry> {
        self.geometry(layout)
    }

    /// A logical pointer position as a buffer-pixel offset from the stage centre.
    fn stage_offset(&self, layout: &Layout, x: f64, y: f64) -> (f64, f64) {
        let stage = layout.stage;
        let factor = self.factor();

        (
            (x - f64::from(stage.x) - f64::from(stage.width) / 2.0) * factor,
            (y - f64::from(stage.y) - f64::from(stage.height) / 2.0) * factor,
        )
    }

    /// Whether the picture is zoomed past the stage, so a drag can move it.
    fn movable(&self, layout: &Layout) -> bool {
        self.zoom.zoomed()
            && self
                .zoom_geometry(layout)
                .is_some_and(|geometry| geometry.overflows(self.zoom.settled(geometry)))
    }

    fn halt_pan(&mut self) {
        self.pan.halt();
        self.pan.drag = None;
    }

    /// `+`, `-`, `0` and `1`, with or without Ctrl. True when `sym` was one of them.
    pub(super) fn zoom_key(
        &mut self,
        layout: &Layout,
        source: &impl ImageSource,
        sym: u32,
    ) -> bool {
        let Some(geometry) = self.zoom_geometry(layout) else {
            return matches!(
                sym,
                0x2b | 0x3d | 0xffab | 0x2d | 0x5f | 0xffad | 0x30 | 0x31
            );
        };
        let now = source.now();
        self.halt_pan();

        match sym {
            0x2b | 0x3d | 0xffab => self.zoom.by(geometry, now, STEP, (0.0, 0.0)),
            0x2d | 0x5f | 0xffad => self.zoom.by(geometry, now, 1.0 / STEP, (0.0, 0.0)),
            0x30 | 0xffb0 => self.zoom.go(geometry, now, None, true),
            0x31 | 0xffb1 => self.zoom.actual_size(geometry, now),
            _ => return false,
        }

        true
    }

    /// Scrolling zooms with Ctrl, pans when zoomed, and otherwise navigates (`None`).
    pub(super) fn zoom_scroll(
        &mut self,
        layout: &Layout,
        source: &impl ImageSource,
        axes: (AxisFrame, AxisFrame),
        ctrl: bool,
    ) -> Option<()> {
        let Some(geometry) = self.zoom_geometry(layout) else {
            return ctrl.then_some(());
        };

        if ctrl {
            let detents = Feed::detents(axes.1);
            let anchor = self.pointer.map_or((0.0, 0.0), |(x, y)| {
                self.stage_offset(layout, f64::from(x), f64::from(y))
            });
            self.halt_pan();
            self.zoom
                .by(geometry, source.now(), STEP.powf(-detents), anchor);
        } else if self.zoom.zoomed() {
            self.pan_scroll(geometry, axes, source);
        } else {
            return None;
        }

        Some(())
    }

    pub(super) fn pinch(&mut self, layout: &Layout, source: &impl ImageSource, event: ImageInput) {
        let Some(geometry) = self.zoom_geometry(layout) else {
            return;
        };
        let now = source.now();

        match event {
            ImageInput::PinchBegin(..) => {
                self.halt_pan();
                let start = self.zoom.place(geometry, now).scale;
                self.pinch = Some((start, self.zoom.target()));
            }
            ImageInput::Pinch(spread) => {
                if let Some((base, _)) = self.pinch {
                    let anchor = self.pointer.map_or((0.0, 0.0), |(x, y)| {
                        self.stage_offset(layout, f64::from(x), f64::from(y))
                    });
                    self.zoom.to(geometry, now, base * spread, anchor);
                }
            }
            ImageInput::PinchCancel => {
                if let Some((_, before)) = self.pinch.take() {
                    self.zoom.go(geometry, now, before, true);
                }
            }
            _ => self.pinch = None,
        }
    }

    /// A press on the stage: a second one soon after the first toggles fit and 100%
    /// about the click; otherwise a zoomed picture starts a drag. True when handled.
    pub(super) fn stage_press(
        &mut self,
        layout: &Layout,
        source: &impl ImageSource,
        (x, y): (f64, f64),
    ) -> bool {
        let Some(geometry) = self.zoom_geometry(layout) else {
            return false;
        };

        if !layout.stage.contains(x as i32, y as i32) {
            return false;
        }

        let now = source.now();
        let twice = self
            .last_press
            .take()
            .is_some_and(|(at, (last_x, last_y))| {
                now.saturating_sub(at) <= DOUBLE_NS && (x - last_x).hypot(y - last_y) <= DOUBLE_PX
            });

        if twice {
            self.halt_pan();
            let anchor = self.stage_offset(layout, x, y);
            self.zoom.toggle(geometry, now, anchor);
        } else {
            self.last_press = Some((now, (x, y)));

            if self.movable(layout) {
                self.pan.halt();
                self.pan.drag = Some((x, y));
                self.zoom.settle();
            }
        }

        true
    }

    pub(super) fn stage_drag(&mut self, layout: &Layout, x: f64, y: f64) {
        let Some((last_x, last_y)) = self.pan.drag else {
            return;
        };

        if let Some(geometry) = self.zoom_geometry(layout) {
            let factor = self.factor();
            let delta = ((x - last_x) * factor, (y - last_y) * factor);
            self.zoom.drag(geometry, delta);
        }

        self.pan.drag = Some((x, y));
    }

    /// The cursor over the stage: a hand on a zoomed picture, closed while dragging.
    pub(super) fn stage_hit(&self, layout: &Layout, x: f64, y: f64) -> PointerHit<usize> {
        if self.pan.drag.is_some() {
            PointerHit::Grabbing
        } else if self.movable(layout) && layout.stage.contains(x as i32, y as i32) {
            PointerHit::Drag
        } else {
            PointerHit::None
        }
    }
}
