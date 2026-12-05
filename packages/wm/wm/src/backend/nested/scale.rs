//! Host surface scale negotiation and logical window geometry.

use super::*;
use crate::scale::Scale;
use stilra_wlclient::{OutputHandler, OutputId, Outputs, ScaleHandler, Scaling, SurfaceScale};

use wayland_client::protocol::wl_output;

#[derive(Default)]
pub(super) struct HostScale {
    surface: Option<SurfaceScale>,
    outputs: Outputs,
    entered: Vec<wl_output::WlOutput>,
    preferred_integer: Option<i32>,
    pub(super) logical: (i32, i32),
    pub(super) applied: Scale,
    needs_place: bool,
    scale_changed: bool,
}

impl HostScale {
    pub(super) fn bind(
        &mut self,
        globals: &Globals,
        surface: &wl_surface::WlSurface,
        queue: &QueueHandle<State>,
        logical: (i32, i32),
    ) {
        self.logical = logical;
        self.needs_place = true;
        self.scale_changed = true;

        let scaling = Scaling::bind(globals, queue);

        if surface.version() >= 3 || scaling.is_fractional() {
            self.surface = Some(SurfaceScale::new(&scaling, surface, queue, ()));
        }

        if surface.version() >= 3 {
            self.outputs = Outputs::new(globals, queue);
        }
    }

    fn preferred(&self) -> Scale {
        let Some(surface) = &self.surface else {
            return Scale::ONE;
        };

        let integer = self.preferred_integer.unwrap_or_else(|| {
            self.outputs
                .iter()
                .filter(|output| self.entered.contains(output.wl_output()))
                .map(|output| output.scale())
                .max()
                // Before the first attach, the host may not have sent enter yet.
                .or_else(|| {
                    if self.entered.is_empty() {
                        self.outputs.iter().next().map(|output| output.scale())
                    } else {
                        None
                    }
                })
                .unwrap_or(1)
        });
        surface.set_fallback(stilra_wlclient::Scale::from_integer(integer));

        Scale::from_120(surface.scale().units())
    }

    pub(super) fn place(&mut self, surface: &wl_surface::WlSurface) {
        if std::mem::take(&mut self.needs_place)
            && let Some(scaling) = &self.surface
        {
            let (width, height) = self.logical;
            scaling.place(
                surface,
                stilra_wlclient::Size::new(width as u32, height as u32),
            );
        }
    }
}

impl State {
    pub(super) fn update_host_geometry(&mut self) {
        let scaling = &mut self.host.scaling;
        let logical = self.host.requested.take().unwrap_or(scaling.logical);

        let preferred = if std::mem::take(&mut scaling.scale_changed) {
            scaling.preferred()
        } else {
            scaling.applied
        };

        if (logical, preferred) == (scaling.logical, scaling.applied) {
            return;
        }

        let ratio = preferred.factor() / scaling.applied.factor();
        let (x, y) = self.host.position;
        scaling.logical = logical;
        scaling.applied = preferred;
        scaling.needs_place = true;
        self.resize_nested_output(preferred.size_to_physical(logical));
        self.dirty.add(self.bounds());
        let x = (x * ratio).clamp(0.0, f64::from(self.w - 1));
        let y = (y * ratio).clamp(0.0, f64::from(self.h - 1));
        self.host.position = (x, y);

        if self.host.pointer_inside {
            self.repoint(0, x, y);
        }
    }
}

impl HostEvents {
    pub(crate) fn output_scale(&self) -> Scale {
        self.scaling.applied
    }

    pub(super) fn logical_pointer(
        &self,
        transform: stilra_scale::Transform,
        size: (i32, i32),
    ) -> (f64, f64) {
        let (x, y) = transform.inverse().point(
            self.position,
            (f64::from(size.0 - 1), f64::from(size.1 - 1)),
        );
        let scale = self.output_scale();

        (scale.to_logical_f64(x), scale.to_logical_f64(y))
    }
}

impl ScaleHandler for State {
    type Key = ();

    fn scale_changed(&mut self, _: (), _: stilra_wlclient::Scale) {
        self.host.scaling.scale_changed = true;
    }
}

impl OutputHandler for State {
    fn outputs(&mut self) -> &mut Outputs {
        &mut self.host.scaling.outputs
    }

    fn output_changed(&mut self, _: OutputId) {
        self.host.scaling.scale_changed = true;
    }

    fn output_removed(&mut self, _: OutputId) {
        let scaling = &mut self.host.scaling;
        scaling.scale_changed = true;
        scaling.entered.retain(|proxy| {
            scaling
                .outputs
                .iter()
                .any(|output| output.wl_output() == proxy)
        });
    }
}

impl Dispatch<wl_surface::WlSurface, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_surface::WlSurface,
        event: wl_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let scaling = &mut state.host.scaling;

        match event {
            wl_surface::Event::PreferredBufferScale { factor } => {
                scaling.preferred_integer = Some(factor);
            }
            wl_surface::Event::Enter { output } => scaling.entered.push(output),
            wl_surface::Event::Leave { output } => scaling.entered.retain(|proxy| *proxy != output),
            _ => return,
        }

        scaling.scale_changed = true;
    }
}

stilra_wlclient::delegate_outputs!(State);
stilra_wlclient::delegate_scaling!(State);
