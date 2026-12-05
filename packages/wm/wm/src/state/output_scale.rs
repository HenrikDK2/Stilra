//! Applying the configured output scale at startup and on reload.

use super::State;
use crate::scale::Scale;
use crate::trace::Event;

impl State {
    /// X root units use one scale across the packed canvas.
    pub fn xscale(&self) -> Scale {
        if self.xnative { Scale::ONE } else { self.scale }
    }

    /// Sets the override from `output { scale }` (120ths).
    /// A change after startup resends output state, resamples shown images
    /// and reconfigures every surface at its new logical size.
    pub fn set_output_scale(
        &mut self,
        units_120: Option<u32>,
        xwayland: wm_core::config::XwaylandScale,
        startup: bool,
    ) {
        self.configured_scale = units_120;
        let native = xwayland == wm_core::config::XwaylandScale::Native;

        self.apply_output_scale(native, startup, false);
    }

    /// Apply host size and scale together before announcing the output geometry.
    pub(crate) fn resize_nested_output(&mut self, (width, height): (i32, i32)) {
        let primary = &mut self.outputs[0].canvas;
        let resized = (width, height) != (primary.w, primary.h);
        primary.w = width;
        primary.h = height;
        self.apply_output_scale(self.xnative, false, resized);
    }

    fn apply_output_scale(&mut self, native: bool, startup: bool, resized: bool) {
        let scale = self
            .configured_scale
            .map_or(self.host.output_scale(), Scale::from_120);
        let changed = scale != self.scale || native != self.xnative;

        if !changed && !startup {
            if resized {
                self.repack_outputs();
                self.trace_output_size();
                self.outputs_changed();
            }

            return;
        }

        self.scale = scale;
        self.xnative = native;

        for output in self.outputs.iter_mut().chain(&mut self.unplugged) {
            output.scale = scale;
        }

        for surface in &mut self.surfaces {
            surface.xnative = native && surface.xclient.is_some();
        }

        self.repack_outputs();
        self.model.set_gap_scale(scale.units_120());
        let client_cursor = self.cursor.source.clone();
        self.cursor.set_scale(scale);

        if client_cursor.is_some() {
            self.cursor.source = client_cursor;
            self.apply_client_cursor();
        }

        crate::scale::border::set(scale);

        let (width, height) = self.logical_size();
        let text = format!("output-scale {}@{width}x{height}", scale.label());
        self.trace.push(Event::Text(text.into()));

        if startup {
            return;
        }

        for index in 0..self.surfaces.len() {
            self.rescale_image(index);
            self.surfaces[index].refresh_geometry(scale);

            // Sizes sent before were in the old logical units.
            self.surfaces[index].configured = None;
        }

        if resized {
            self.trace_output_size();
            self.outputs_changed();
            return;
        }

        self.announce_scale();

        // Every image changed size: drop blur tiles built from the old ones.
        let bounds = self.bounds();
        self.dirty.add(bounds);

        for surface in &self.surfaces {
            self.backdrop.damage(surface.id, bounds, &mut self.dirty);
        }

        self.arrange();
    }
}
