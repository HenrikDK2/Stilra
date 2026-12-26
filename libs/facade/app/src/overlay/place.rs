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
    wayland_client::{QueueHandle, protocol::wl_compositor::WlCompositor},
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
    /// Waiting for a fullscreen configure to learn the output size.
    measuring: bool,
    /// Surface scale when the margin was last computed.
    scale: Option<Scale>,
}

/// Margin from the top edge: `fraction` of `height`, kept fully on screen.
fn top_margin(height: u32, dialog: u32, fraction: f64) -> i32 {
    let room = i64::from(height) - i64::from(dialog) - i64::from(CLEARANCE);
    let top = (f64::from(height) * fraction).round() as i64;

    top.clamp(0, room.max(0)) as i32
}

impl Placed {
    fn finish(&mut self, height: u32, scale: Scale) -> i32 {
        self.measuring = false;
        self.scale = Some(scale);
        if height > 0 {
            top_margin(height, self.size.height, self.fraction)
        } else {
            self.fallback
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
            measuring: true,
            scale: None,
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
        let Some(placed) = self.placed.as_mut().filter(|placed| placed.measuring) else {
            return false;
        };

        let Some(view) = &mut self.view else {
            return false;
        };

        let Some(layer) = view.layer() else {
            return false;
        };

        let top = placed.finish(output.height, view.scale());
        let role = layer.role();
        role.set_anchor(Anchor::Top | Anchor::Left | Anchor::Right);
        role.set_size(placed.size.width, placed.size.height);
        role.set_margin(top, CLEARANCE, 0, CLEARANCE);
        layer.surface().commit();
        // An unmapped layer gets no second configure, so apply the size the
        // compositor will grant: the dialog, narrowed by the side clearance.
        let width = placed_width(placed.size.width, output.width);
        view.configure(Size::new(width, placed.size.height));

        true
    }

    /// Measure again after the output's size or scale changed.
    pub(super) fn remeasure(&mut self) {
        let Some(placed) = self.placed.as_mut().filter(|placed| !placed.measuring) else {
            return;
        };

        // An unmapped layer gets no configure, so wait until a frame was painted.
        let Some(layer) = self
            .view
            .as_ref()
            .filter(|view| !view.pending() && !view.size().is_empty())
            .and_then(|view| view.layer())
        else {
            return;
        };

        let role = layer.role();
        role.set_anchor(Anchor::all());
        role.set_size(0, 0);
        role.set_margin(0, 0, 0, 0);
        layer.surface().commit();
        placed.measuring = true;
    }

    /// Measure again when the surface scale differs from the one placement used.
    pub(super) fn remeasure_if_scaled(&mut self) {
        let scale = self.view.as_ref().map(|view| view.scale());

        if self
            .placed
            .as_ref()
            .is_some_and(|placed| placed.scale != scale)
        {
            self.remeasure();
        }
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
        size: Size::new(480, 240),
        fraction: 0.2,
        fallback: 16,
        measuring: true,
        scale: Some(Scale::ONE),
    };
    let scale = Scale::from_units(150);
    assert_eq!(placed.finish(240, scale), 0);
    assert!(!placed.measuring);
    assert_eq!(placed.scale, Some(scale));
}
