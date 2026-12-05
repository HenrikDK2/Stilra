//! Applying configured output scales and positions at startup and on reload.

use super::State;
use crate::scale::Scale;
use crate::trace::Event;
use wm_core::config::{NamedOutput, XwaylandScale};

impl State {
    /// X root units use one scale across the packed canvas.
    pub fn xscale(&self) -> Scale {
        if self.xnative { Scale::ONE } else { self.scale }
    }

    /// Sets each output's scale (`output NAME { scale }`, else `output { scale }`,
    /// else the host scale) and logical position (`output NAME { position }`). A change
    /// re-places the outputs, resends output state, and moves every surface
    /// to its output's scale on the next arrange.
    pub fn set_output_scales(
        &mut self,
        scale_120: Option<u32>,
        named: &[NamedOutput],
        xwayland: XwaylandScale,
        startup: bool,
    ) {
        let native = xwayland == XwaylandScale::Native;
        let mut changed = native != self.xnative;
        self.xnative = native;

        let fallback = self.host.output_scale();

        for output in self.outputs.iter_mut().chain(&mut self.unplugged) {
            let settings = named.iter().find(|o| o.name == output.name);
            let units = settings.and_then(|o| o.scale_120).or(scale_120);
            let scale = units.map_or(fallback, Scale::from_120);
            let position = settings.and_then(|o| o.position);

            changed |= scale != output.scale || position != output.configured_position;
            output.scale = scale;
            output.configured_position = position;
        }

        self.configured_scale = named
            .iter()
            .find(|output| output.name == self.outputs[0].name)
            .and_then(|output| output.scale_120)
            .or(scale_120);

        if !changed && !startup {
            return;
        }

        self.repack_outputs();
        self.trace_scale();

        if startup {
            self.sync_output_gap_scales();

            if changed {
                self.trace_outputs();
            }

            return;
        }

        self.trace_outputs();
        self.outputs_changed();
    }

    /// Apply host size and scale together before announcing the output geometry.
    pub(crate) fn resize_nested_output(&mut self, (width, height): (i32, i32)) {
        let scale = self
            .configured_scale
            .map_or(self.host.output_scale(), Scale::from_120);
        let primary = &mut self.outputs[0];
        let resized = (width, height) != (primary.canvas.w, primary.canvas.h);
        let scale_changed = primary.scale != scale;

        if !resized && !scale_changed {
            return;
        }

        primary.canvas.w = width;
        primary.canvas.h = height;
        primary.scale = scale;
        self.repack_outputs();

        if scale_changed {
            self.trace_scale();
        }

        if resized {
            self.trace_output_size();
        }

        self.outputs_changed();
    }

    fn trace_scale(&mut self) {
        let (width, height) = self.outputs[0].logical_size();
        let text = format!("output-scale {}@{width}x{height}", self.scale.label());
        self.trace.push(Event::Text(text.into()));
    }

    pub(super) fn sync_output_gap_scales(&mut self) {
        for (index, output) in self.outputs.iter().enumerate() {
            self.model
                .set_monitor_gap_scale(index, output.scale.units_120());
        }
    }

    /// Loads cursor images for the scale of the output under the pointer.
    pub(crate) fn follow_cursor_scale(&mut self) {
        let index = self.output_at(self.host.position);
        let scale = self.outputs[index].scale;

        if scale == self.cursor.scale() {
            return;
        }

        let client_cursor = self.cursor.source.clone();
        self.cursor.set_scale(scale);

        if client_cursor.is_some() {
            self.cursor.source = client_cursor;
            self.apply_client_cursor();
        }
    }
}
