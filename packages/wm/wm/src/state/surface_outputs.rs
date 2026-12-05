//! `wl_surface.enter` and `leave`: each mapped surface is on every output
//! its rectangle overlaps. Hidden and unmapped surfaces are on none.

use super::State;
use crate::handlers::output::output_id;
use wayland_server::Resource;
use wayland_server::protocol::wl_output;

/// Bit of output `id` in `Surface::entered`.
pub(crate) fn output_bit(id: u32) -> u32 {
    1 << (id % 32)
}

impl State {
    /// Outputs surface `index` is shown on, as a mask of `output_bit`s.
    fn output_mask(&self, index: usize) -> u32 {
        let surface = &self.surfaces[index];

        let Some(rect) = surface.rect.filter(|_| surface.mapped) else {
            return 0;
        };

        self.outputs
            .iter()
            .filter(|output| {
                let overlap = output.canvas.clip(rect);
                overlap.w > 0 && overlap.h > 0
            })
            .fold(0, |mask, output| mask | output_bit(output.id))
    }

    /// Sends `enter` and `leave` for every surface whose outputs changed.
    /// Runs after each arrange; unchanged surfaces cost one compare.
    pub(crate) fn sync_surface_outputs(&mut self) {
        for index in 0..self.surfaces.len() {
            let mask = self.output_mask(index);
            let surface = &self.surfaces[index];
            let old = surface.entered;

            if mask == old {
                continue;
            }

            for object in &self.wl_outputs {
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

            self.surfaces[index].entered = mask;

            // Foreign toplevel handles report the same outputs.
            self.foreign.changed();
        }
    }

    /// A client bound `object` late (hotplug, or after mapping): its
    /// surfaces already on that output enter it now.
    pub(crate) fn enter_bound_output(&self, object: &wl_output::WlOutput) {
        let bit = output_bit(output_id(object));

        for surface in &self.surfaces {
            if surface.entered & bit != 0 && surface.obj.id().same_client_as(&object.id()) {
                surface.obj.enter(object);
            }
        }
    }
}
