//! Applying configured output scales and positions at startup and on reload.

use crate::output::relayout::OutputRelayoutState;
use crate::state::State;
use crate::trace::Event;
use crate::{prelude::*, scale::Scale};
use wm_core::config::{NamedOutput, XwaylandScale};
use wm_output::apply::{Applied, ScaleContext, ScaleRequest, apply_scales};

/// Output scale behaviour of the compositor.
pub trait OutputScaleState {
    /// X root units use one scale across the packed canvas.
    fn xscale(&self) -> Scale;
    /// Applies each output's configured scale, position and transform (see
    /// [`apply_scales`]). A change re-places the outputs, resends output state,
    /// and moves every surface to its output's scale on the next arrange.
    fn set_output_scales(
        &mut self,
        scale_120: Option<u32>,
        named: &[NamedOutput],
        xwayland: XwaylandScale,
        startup: bool,
    );
    /// Applies named HDR switches on the headless backend. The backend default
    /// fills unset switches, including for outputs that are currently unplugged.
    fn set_named_hdr(
        &mut self,
        named: &[NamedOutput],
        global: Option<wm_core::config::HdrMode>,
        settings: &crate::render::output_color::Settings,
    );
    /// The `hdr` mode of output `name`: runtime choice, config, `output { hdr }`.
    fn hdr_mode(&self, name: &str) -> Option<wm_core::config::HdrMode>;
    /// Re-evaluates every output's HDR switch: runtime mode, then config, then default.
    fn reapply_hdr(&mut self, settings: &crate::render::output_color::Settings);
    fn sync_per_output_hdr(&mut self, settings: &crate::render::output_color::Settings);
    fn mixed_hdr(&self) -> bool;
    fn trace_scale(&mut self);
    fn sync_output_gap_scales(&mut self);
    /// Loads cursor images for the scale of the output under the pointer.
    fn follow_cursor_scale(&mut self);
}

impl OutputScaleState for State {
    #[inline]
    fn xscale(&self) -> Scale {
        self.displays.scaling.xscale(self.scale)
    }

    fn set_output_scales(
        &mut self,
        scale_120: Option<u32>,
        named: &[NamedOutput],
        xwayland: XwaylandScale,
        startup: bool,
    ) {
        let scope_damage = !startup && !self.clock.presentation && self.outputs.len() > 1;
        let prior_canvas = self.bounds();
        let pointer = self.pointer_spot();

        let context = ScaleContext {
            policy: &mut self.displays.scaling,
            outputs: &mut self.outputs,
            unplugged: &mut self.displays.unplugged,
        };

        let request = ScaleRequest {
            scale_120,
            named,
            xwayland,
            record_previous: scope_damage,
        };

        let Applied { changed, previous } = apply_scales(context, &request);

        if !changed && !startup {
            return;
        }

        if self.repack_outputs() {
            self.stop_direct_captures();
        }
        self.keep_pointer(&pointer);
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

    fn set_named_hdr(
        &mut self,
        named: &[NamedOutput],
        global: Option<wm_core::config::HdrMode>,
        settings: &crate::render::output_color::Settings,
    ) {
        let configured: Vec<_> = named
            .iter()
            .filter_map(|output| Some((output.name.clone(), output.hdr?)))
            .collect();
        if self.hdr.per_output.is_some() {
            let hdr = &mut self.hdr;
            let outputs = self.outputs.iter().chain(&self.displays.unplugged);
            hdr.overrides.retain(|(name, _)| {
                let description = outputs
                    .clone()
                    .find(|output| output.name == *name)
                    .map_or("", |output| output.description.as_str());
                lookup_hdr(&hdr.named, name, description).or(hdr.global)
                    == lookup_hdr(&configured, name, description).or(global)
            });
        }

        self.hdr.named = configured;
        self.hdr.global = global;
        self.reapply_hdr(settings);
    }

    fn hdr_mode(&self, name: &str) -> Option<wm_core::config::HdrMode> {
        let description = self
            .outputs
            .iter()
            .chain(&self.displays.unplugged)
            .find(|output| output.name == name)
            .map_or("", |output| output.description.as_str());

        lookup_hdr(&self.hdr.overrides, name, "")
            .or_else(|| lookup_hdr(&self.hdr.named, name, description))
            .or(self.hdr.global)
    }

    fn reapply_hdr(&mut self, settings: &crate::render::output_color::Settings) {
        use wm_core::config::HdrMode;

        let Some(default) = self.hdr.per_output else {
            return;
        };

        let was_mixed = self.mixed_hdr();
        let mut changed = false;

        let plugged = self.outputs.len();

        for index in 0..plugged + self.displays.unplugged.len() {
            let output = if index < plugged {
                &self.outputs[index]
            } else {
                &self.displays.unplugged[index - plugged]
            };

            let hdr = match self.hdr_mode(&output.name) {
                Some(HdrMode::On) => true,
                Some(HdrMode::Off) => false,
                Some(HdrMode::Auto) => self
                    .hdr
                    .auto
                    .iter()
                    .any(|(held, auto)| *held == output.name && auto.engaged()),
                None => default,
            };

            let output = if index < plugged {
                &mut self.outputs[index]
            } else {
                &mut self.displays.unplugged[index - plugged]
            };

            if output.hdr != hdr {
                output.hdr = hdr;
                changed = true;
                self.dirty.add(output.canvas);
            }
        }

        let has_stage = self.render.output_color.is_some();
        self.sync_per_output_hdr(settings);

        if changed
            && has_stage
            && let Some(hdr) = &self.render.output_color
        {
            if was_mixed != self.mixed_hdr() {
                let tuning = hdr.tuning.clone();
                crate::render::sdr_output::configure(self, &tuning);
            }

            crate::render::hdr_surface::invalidate_shadows(self);
            self.announce_output_color();
        }
    }

    fn sync_per_output_hdr(&mut self, settings: &crate::render::output_color::Settings) {
        use crate::render::output_color::{self, start_with_target};

        if self.hdr.per_output.is_none() {
            return;
        }

        if self.outputs.iter().any(|output| output.hdr) {
            if self.render.output_color.is_none() {
                let pixels =
                    crate::backend::kms::Pixels::Memory(vec![0; self.frame_bytes() / 4].into());
                start_with_target(self, settings.clone(), pixels);
            }
        } else if output_color::stop(self).is_some() {
            self.set_output_color(Default::default());
            output_color::start_sdr(self, settings.clone());
            self.dirty.add(self.bounds());
        }
    }

    #[inline]
    fn mixed_hdr(&self) -> bool {
        self.hdr.per_output.is_some()
            && self.render.output_color.is_some()
            && self.outputs.iter().any(|output| !output.hdr)
    }

    #[inline]
    fn trace_scale(&mut self) {
        let (width, height) = self.outputs[0].logical_size();
        let text = format!("output-scale {}@{width}x{height}", self.scale.label());
        self.trace.push(Event::Text(text.into()));
    }

    fn sync_output_gap_scales(&mut self) {
        for (index, output) in self.outputs.iter().enumerate() {
            self.model
                .set_monitor_gap_scale(index, output.scale.units_120());
        }
    }

    fn follow_cursor_scale(&mut self) {
        let index = self.output_at(self.pointer.hover.position);
        let scale = self.outputs[index].scale;

        if scale == self.pointer.cursor.scale() {
            return;
        }

        let client_cursor = self.pointer.cursor.source.clone();
        self.pointer.cursor.set_scale(scale);

        if client_cursor.is_some() {
            self.pointer.cursor.source = client_cursor;
            self.apply_client_cursor();
        }
    }
}

fn lookup_hdr(
    list: &[(String, wm_core::config::HdrMode)],
    connector: &str,
    description: &str,
) -> Option<wm_core::config::HdrMode> {
    let lookup = |name| {
        list.iter()
            .find(|(held, _)| held == name)
            .map(|(_, mode)| *mode)
    };
    (!description.is_empty())
        .then(|| lookup(description))
        .flatten()
        .or_else(|| lookup(connector))
}
