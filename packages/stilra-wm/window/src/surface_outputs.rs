//! `wl_surface.enter` and `leave`: each mapped surface is on every output
//! its rectangle overlaps. Hidden and unmapped surfaces are on none.

use wayland_server::{Resource, protocol::wl_output};
use wm_core_api::layout::Rect;
use wm_output::outputs::Output;
use wm_state::State;
use wm_state::output_bit;

fn overlaps(outputs: &[Output], rect: Rect) -> (u32, Option<u32>) {
    let mut mask = 0;
    let mut primary = None;
    let mut largest = 0;

    for output in outputs {
        let overlap = output.canvas.clip(rect);

        if overlap.w <= 0 || overlap.h <= 0 {
            continue;
        }

        mask |= output_bit(output.id);
        let area = i64::from(overlap.w) * i64::from(overlap.h);

        if area > largest {
            largest = area;
            primary = Some(output.id);
        }
    }

    (mask, primary)
}

/// Surface outputs behaviour of the compositor.
pub trait SurfaceOutputsState {
    /// Sends `enter` and `leave` for every surface whose outputs changed.
    /// Runs after each arrange; unchanged surfaces cost one compare. `output_id` reads the id
    /// a `wl_output` object carries.
    fn sync_surface_outputs(&mut self, output_id: impl Fn(&wl_output::WlOutput) -> u32);
    /// A client bound `object` late (hotplug, or after mapping): its
    /// surfaces already on that output enter it now.
    fn enter_bound_output(
        &self,
        object: &wl_output::WlOutput,
        output_id: impl Fn(&wl_output::WlOutput) -> u32,
    );
}

impl SurfaceOutputsState for State {
    fn sync_surface_outputs(&mut self, output_id: impl Fn(&wl_output::WlOutput) -> u32) {
        for surface in &mut self.surfaces {
            let (mask, primary) = surface
                .rect
                .filter(|_| surface.mapped)
                .map_or((0, None), |rect| overlaps(&self.outputs, rect));

            let several = self.views.several();

            if surface.output != primary && several {
                let color = |id| self.views.color_of(id, self.render.output_color.as_deref());

                if color(surface.output) != color(primary) {
                    self.displays
                        .color
                        .surface_preferred(&surface.obj, false, color(primary));
                }
            } else if surface.output != primary
                && self.hdr.per_output.is_some()
                && self.render.output_color.is_some()
            {
                let sdr = |id| {
                    // perf-ok: small bounded `outputs`; linear scan beats building an index
                    self.outputs
                        .iter()
                        .any(|output| Some(output.id) == id && !output.hdr)
                };

                if sdr(surface.output) != sdr(primary) {
                    self.displays
                        .color
                        .surface_preferred(&surface.obj, sdr(primary), None);
                }
            }

            surface.output = primary;
            surface.last_output = primary.or(surface.last_output);
            let old = surface.entered;

            if mask == old {
                continue;
            }

            for object in &self.displays.wl {
                if !object.is_alive() || !object.id().same_client_as(&surface.obj.id()) {
                    continue;
                }

                let bit = output_bit(output_id(object));

                if mask & bit != 0 && old & bit == 0 {
                    surface.obj.enter(object);
                } else if mask & bit == 0 && old & bit != 0 {
                    surface.obj.leave(object);
                }
            }

            surface.entered = mask;

            // Foreign toplevel handles report the same outputs.
            self.shell.foreign.changed();
        }
    }

    fn enter_bound_output(
        &self,
        object: &wl_output::WlOutput,
        output_id: impl Fn(&wl_output::WlOutput) -> u32,
    ) {
        let bit = output_bit(output_id(object));

        for surface in &self.surfaces {
            if surface.entered & bit != 0 && surface.obj.id().same_client_as(&object.id()) {
                surface.obj.enter(object);
            }
        }
    }
}
