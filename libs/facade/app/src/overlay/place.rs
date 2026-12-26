//! Top-anchored layer dialogs placed a fraction of the way down their output.
//!
//! The surface starts anchored to every edge so its first configure reports the
//! output's logical size. The configure handler then anchors it to the top with
//! the computed margin before any buffer is attached. Output or scale changes
//! repeat the measurement.

use super::Overlay;
use stilra_wlclient::{
    LayerSurface, Scale, Size,
    layer::{Anchor, KeyboardInteractivity, Layer, ZwlrLayerShellV1},
    wayland_client::{
        Connection, Dispatch, QueueHandle,
        protocol::{
            wl_callback::{self, WlCallback},
            wl_compositor::WlCompositor,
        },
    },
};

/// Gap kept between the dialog and the bottom edge and the sides.
const CLEARANCE: i32 = 16;

/// Dialog placement request.
pub(super) struct TopPlacement<'a> {
    pub name: &'a str,
    pub size: Size,
    pub fraction: f64,
    /// Top margin used when the compositor reports no output height.
    pub fallback: i32,
}

/// Placement progress of a live surface.
pub(super) struct Placed {
    size: Size,
    fraction: f64,
    fallback: i32,
    phase: Phase,
}

#[derive(Debug, PartialEq)]
enum Phase {
    Draining,
    Measuring,
    Placed(Scale),
}

/// Margin from the top edge: `fraction` of `height`, kept fully on screen.
fn top_margin(height: u32, dialog: u32, fraction: f64) -> i32 {
    let room = i64::from(height) - i64::from(dialog) - i64::from(CLEARANCE);
    let top = (f64::from(height) * fraction).round() as i64;

    top.clamp(0, room.max(0)) as i32
}

impl Placed {
    fn finish(&mut self, output: Size, scale: Scale) -> Option<(Size, i32)> {
        if self.phase != Phase::Measuring {
            return None;
        }

        self.phase = Phase::Placed(scale);
        let top = if output.height > 0 {
            top_margin(output.height, self.size.height, self.fraction)
        } else {
            self.fallback
        };

        let width = placed_width(self.size.width, output.width);
        Some((Size::new(width, self.size.height), top))
    }

    fn synced(&mut self) {
        if self.phase == Phase::Draining {
            self.phase = Phase::Measuring;
        }
    }
}

impl Dispatch<WlCallback, ()> for Overlay {
    fn event(
        app: &mut Self,
        _: &WlCallback,
        _: wl_callback::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(placed) = &mut app.placed {
            placed.synced();
        }
    }
}

impl Overlay {
    /// Create the fullscreen surface that measures the output before placement.
    pub(super) fn place_top(
        &mut self,
        place: TopPlacement<'_>,
        (compositor, shell): (&WlCompositor, &ZwlrLayerShellV1),
        queue: &QueueHandle<Self>,
    ) -> LayerSurface {
        self.placed = Some(Placed {
            size: place.size,
            fraction: place.fraction,
            fallback: place.fallback,
            phase: Phase::Measuring,
        });

        LayerSurface::builder(Layer::Overlay)
            .namespace(place.name)
            .exclusive_zone(-1)
            .keyboard(KeyboardInteractivity::Exclusive)
            .anchor(Anchor::all())
            .build(compositor, shell, queue, ())
    }

    /// Consume a configure that reports the measured output size.
    pub(super) fn measured(&mut self, output: Size) -> bool {
        let (Some(placed), Some(view)) = (&mut self.placed, &mut self.view) else {
            return false;
        };
        let Some(layer) = view.layer() else {
            return false;
        };

        let Some((size, top)) = placed.finish(output, view.scale()) else {
            return placed.phase == Phase::Draining;
        };
        let role = layer.role();
        role.set_anchor(Anchor::Top | Anchor::Left | Anchor::Right);
        role.set_size(placed.size.width, placed.size.height);
        role.set_margin(top, CLEARANCE, 0, CLEARANCE);
        layer.surface().commit();
        // An unmapped layer gets no second configure, so apply the measured size now.
        view.configure(size);

        true
    }

    /// Measure again after the output's size or scale changed.
    pub(super) fn remeasure(&mut self, scale: Option<Scale>) {
        let (Some(placed), Some(view)) = (&mut self.placed, &self.view) else {
            return;
        };

        // An unmapped layer gets no configure. Wait for the first paint.
        if view.pending()
            || view.size().is_empty()
            || !matches!(placed.phase, Phase::Placed(last) if Some(last) != scale)
        {
            return;
        }

        let Some(layer) = view.layer() else { return };
        let role = layer.role();
        role.set_anchor(Anchor::all());
        role.set_size(0, 0);
        role.set_margin(0, 0, 0, 0);
        // Drain queued dialog configures before the fullscreen commit.
        // The compositor can configure synchronously during that commit.
        placed.phase = Phase::Draining;
        self.display.sync(&self.queue, ());
        layer.surface().commit();
    }
}

fn placed_width(dialog_width: u32, output_width: u32) -> u32 {
    if output_width > 0 {
        let room = output_width.saturating_sub(2 * CLEARANCE as u32);
        dialog_width.min(room.max(1))
    } else {
        dialog_width
    }
}

#[cfg(test)]
mod tests {
    use super::placed_width;

    #[test]
    fn zero_output_width_keeps_dialog_width_instead_of_collapsing_to_one_px() {
        assert_eq!(placed_width(480, 0), 480);
        assert_eq!(placed_width(480, 300), 268);
        assert_eq!(placed_width(480, 10), 1);
    }
}

#[test]
fn equal_height_measurement_finishes_after_scale_change() {
    let mut placed = Placed {
        size: Size::new(560, 272),
        fraction: 0.2,
        fallback: 16,
        phase: Phase::Draining,
    };
    let scale = Scale::from_units(150);
    let dialog = placed.size;
    let output = Size::new(1920, 272);
    assert_eq!(placed.finish(dialog, scale), None);
    assert_eq!(placed.phase, Phase::Draining);
    placed.synced();
    assert_eq!(placed.finish(output, scale), Some((dialog, 0)));
    assert_eq!(placed.phase, Phase::Placed(scale));
    assert_eq!(placed.finish(dialog, scale), None);
}
