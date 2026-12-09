//! Applying configured output scales and positions at startup and on reload.

use crate::scale::Scale;
use crate::state::State;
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
        let nested = self.host.has_windows();
        let scope_damage = !startup && !self.presentation_clock && self.outputs.len() > 1;
        let prior_canvas = self.bounds();
        let mut previous = Vec::new();

        for output in self.outputs.iter_mut().chain(&mut self.unplugged) {
            let settings = named.iter().find(|o| o.name == output.name);
            let units = settings.and_then(|o| o.scale_120).or(scale_120);
            let scale = units.map_or(fallback, Scale::from_120);
            let position = settings.and_then(|o| o.position);

            let transform = if self.output_transforms {
                settings.map_or_default(|o| o.transform)
            } else {
                stilra_scale::Transform::Normal
            };

            let output_changed = scale != output.scale
                || position != output.configured_position
                || transform != output.transform;
            changed |= output_changed;

            if scope_damage && output.global.is_some() {
                previous.push((output.id, output.canvas, output_changed));
            }

            output.scale = scale;
            output.configured_position = position;

            if nested {
                // The host window is sized in displayed coordinates.
                output.transform = transform;
            } else {
                output.set_transform(transform);
            }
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
            self.sync_output_monitors();

            if changed {
                self.trace_outputs();
            }

            return;
        }

        self.trace_outputs();

        if scope_damage && prior_canvas == self.bounds() {
            for (id, before, changed) in previous {
                let Some(after) = self.outputs.iter().find(|output| output.id == id) else {
                    continue;
                };

                let after = after.canvas;

                if before != after || changed {
                    self.damage_output_layout(after);
                }

                if before != after {
                    self.damage_output_layout(before);
                }
            }

            self.refresh_output_layout();
        } else {
            self.outputs_changed();
        }
    }

    /// Applies named HDR switches on the headless backend. The backend default
    /// fills unset switches, including for outputs that are currently unplugged.
    pub(crate) fn set_named_hdr(
        &mut self,
        named: &[NamedOutput],
        global: Option<wm_core::config::HdrMode>,
        settings: &crate::render::output_color::Settings,
    ) {
        self.named_hdr = named
            .iter()
            .filter_map(|output| Some((output.name.clone(), output.hdr?)))
            .collect();
        self.global_hdr = global;
        self.reapply_hdr(settings);
    }

    /// The `hdr` mode of output `name`: runtime choice, config, `output { hdr }`.
    pub(crate) fn hdr_mode(&self, name: &str) -> Option<wm_core::config::HdrMode> {
        let lookup = |list: &[(String, wm_core::config::HdrMode)]| {
            list.iter()
                .find(|(held, _)| held == name)
                .map(|(_, mode)| *mode)
        };

        lookup(&self.hdr_override)
            .or_else(|| lookup(&self.named_hdr))
            .or(self.global_hdr)
    }

    /// Re-evaluates every output's HDR switch: runtime mode, then config, then default.
    pub(crate) fn reapply_hdr(&mut self, settings: &crate::render::output_color::Settings) {
        use wm_core::config::HdrMode;

        let Some(default) = self.per_output_hdr else {
            return;
        };

        let mut changed = false;

        let plugged = self.outputs.len();

        for index in 0..plugged + self.unplugged.len() {
            let output = if index < plugged {
                &self.outputs[index]
            } else {
                &self.unplugged[index - plugged]
            };

            let hdr = match self.hdr_mode(&output.name) {
                Some(HdrMode::On) => true,
                Some(HdrMode::Off) => false,
                Some(HdrMode::Auto) => self
                    .hdr_auto
                    .iter()
                    .any(|(held, auto)| *held == output.name && auto.engaged()),
                None => default,
            };

            let output = if index < plugged {
                &mut self.outputs[index]
            } else {
                &mut self.unplugged[index - plugged]
            };

            if output.hdr != hdr {
                output.hdr = hdr;
                changed = true;
                self.dirty.add(output.canvas);
            }
        }

        let has_stage = self.output_color.is_some();
        self.sync_per_output_hdr(settings);

        if changed && has_stage && self.output_color.is_some() {
            self.announce_output_color();
        }
    }

    pub(crate) fn sync_per_output_hdr(&mut self, settings: &crate::render::output_color::Settings) {
        use crate::render::output_color::{self, start_with_target};

        if self.per_output_hdr.is_none() {
            return;
        }

        if self.outputs.iter().any(|output| output.hdr) {
            if self.output_color.is_none() {
                let pixels =
                    crate::backend::kms::Pixels::Memory(vec![0; self.frame_bytes() / 4].into());
                start_with_target(self, settings.clone(), pixels);
            }
        } else if self.output_color.take().is_some() {
            self.set_output_color(Default::default());
            output_color::start_sdr(self, settings.clone());
            self.dirty.add(self.bounds());
        }
    }

    pub(crate) fn mixed_hdr(&self) -> bool {
        self.per_output_hdr.is_some()
            && self.output_color.is_some()
            && self.outputs.iter().any(|output| !output.hdr)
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
