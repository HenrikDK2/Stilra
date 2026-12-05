use super::*;
use crate::state::Output;
use wayland_protocols::xdg::xdg_output::zv1::server::{
    zxdg_output_manager_v1 as xdg_output_manager, zxdg_output_v1 as xdg_output,
};

pub(crate) type XdgOutput = xdg_output::ZxdgOutputV1;

/// Registers the xdg-output manager and one `wl_output` global per output.
pub fn register(display: &DisplayHandle, state: &mut State) {
    display.create_global::<State, xdg_output_manager::ZxdgOutputManagerV1, _>(3, ());

    for index in 0..state.outputs.len() {
        state.register_output(display, index);
    }
}

/// Output id carried by a `wl_output` object; 0 for foreign objects.
pub(crate) fn output_id(object: &wl_output::WlOutput) -> u32 {
    object.data::<u32>().copied().unwrap_or(0)
}

impl GlobalDispatch<wl_output::WlOutput, u32> for State {
    fn bind(
        s: &mut State,
        _: &DisplayHandle,
        _: &Client,
        new: New<wl_output::WlOutput>,
        id: &u32,
        init: &mut DataInit<'_, State>,
    ) {
        let out = init.init(new, *id);

        // A client can bind a global the compositor removed a moment ago.
        let Some(output) = s.outputs.iter().find(|output| output.id == *id) else {
            return;
        };

        let client_output = client_output(s, output, &out);
        send_geometry(output, &out, client_output.position);
        send_mode(output, &out);

        if out.version() >= 4 {
            out.name(output.name.clone());
            out.description(format!("wm output {}", output.name));
        }

        if out.version() >= 2 {
            out.scale(client_output.scale.integer_ceil());
            out.done()
        }

        s.panel.output_enter(&out);
        s.wl_outputs.push(out);
        s.foreign.changed();
    }
}
requests!(wl_output::WlOutput, u32, |_s, _obj, _req, _ud, _init| {});

/// Logical position and physical size in millimeters at 96 dpi.
fn send_geometry(output: &Output, object: &wl_output::WlOutput, (x, y): (i32, i32)) {
    object.geometry(
        x,
        y,
        output.canvas.w * 254 / 960,
        output.canvas.h * 254 / 960,
        wl_output::Subpixel::Unknown,
        "wm".into(),
        "Phase 1".into(),
        wl_output::Transform::Normal,
    );
}

struct ClientOutput {
    position: (i32, i32),
    size: (i32, i32),
    scale: crate::scale::Scale,
}

/// Xwayland has one root coordinate space spanning the packed canvas.
fn client_output(state: &State, output: &Output, object: &wl_output::WlOutput) -> ClientOutput {
    if object
        .client()
        .is_some_and(|client| client.get_data::<crate::xwayland::Peer>().is_some())
    {
        let scale = state.xscale();
        let canvas = output.canvas;
        let (x, y) = scale.size_to_logical((canvas.x, canvas.y));
        let (right, bottom) = scale.size_to_logical((canvas.x + canvas.w, canvas.y + canvas.h));
        ClientOutput {
            position: (x, y),
            size: (right - x, bottom - y),
            scale,
        }
    } else {
        ClientOutput {
            position: output.position,
            size: output.logical_size(),
            scale: output.scale,
        }
    }
}

fn send_mode(output: &Output, object: &wl_output::WlOutput) {
    object.mode(
        wl_output::Mode::Current | wl_output::Mode::Preferred,
        output.canvas.w,
        output.canvas.h,
        output.refresh_mhz,
    );
}

global!(xdg_output_manager::ZxdgOutputManagerV1);

requests!(
    xdg_output_manager::ZxdgOutputManagerV1,
    (),
    |state, _manager, req, _data, init| {
        let xdg_output_manager::Request::GetXdgOutput { id, output } = req else {
            return;
        };

        let object = init.init(id, output);
        send_xdg_output(state, &object, true);

        // Version 3 drops xdg_output.done; wl_output.done ends the batch.
        if object.version() < 3 {
            object.done();
        } else if let Some(output) = object.data::<wl_output::WlOutput>()
            && output.version() >= 2
        {
            output.done();
        }

        state.xdg_outputs.push(object);
    }
);

requests!(
    xdg_output::ZxdgOutputV1,
    wl_output::WlOutput,
    |state, object, req, _data, _init| {
        if let xdg_output::Request::Destroy = req {
            state.xdg_outputs.retain(|known| known != object);
        }
    }
);

/// Logical position and size, plus stable metadata on the first batch.
fn send_xdg_output(state: &State, object: &xdg_output::ZxdgOutputV1, initial: bool) {
    let Some(wl) = object.data::<wl_output::WlOutput>() else {
        return;
    };

    let Some(output) = state.output_by_id(output_id(wl)) else {
        return;
    };

    let client_output = client_output(state, output, wl);
    let (x, y) = client_output.position;
    let (width, height) = client_output.size;
    object.logical_position(x, y);
    object.logical_size(width, height);

    if initial && object.version() >= 2 {
        object.name(output.name.clone());
        object.description(format!("wm output {}", output.name));
    }
}

impl State {
    /// Creates the `wl_output` global of output `index`.
    pub fn register_output(&mut self, display: &DisplayHandle, index: usize) {
        let id = self.outputs[index].id;
        let global = display.create_global::<State, wl_output::WlOutput, _>(4, id);
        self.outputs[index].global = Some(global);
    }

    pub fn output_by_id(&self, id: u32) -> Option<&Output> {
        self.outputs.iter().find(|output| output.id == id)
    }

    /// Resends output geometry, scale, mode and logical size after the
    /// layout or a scale changed, then the preferred scale of every surface.
    pub fn announce_scale(&mut self) {
        self.xdg_outputs.retain(Resource::is_alive);
        self.wl_outputs.retain(Resource::is_alive);

        for object in &self.wl_outputs {
            let Some(output) = self.output_by_id(output_id(object)) else {
                continue;
            };

            let client_output = client_output(self, output, object);
            send_geometry(output, object, client_output.position);
            send_mode(output, object);

            if object.version() >= 2 {
                object.scale(client_output.scale.integer_ceil());
            }
        }

        for object in &self.xdg_outputs {
            send_xdg_output(self, object, false);

            if object.version() < 3 {
                object.done();
            }
        }

        for output in &self.wl_outputs {
            if output.version() >= 2 {
                output.done();
            }
        }

        for surface in &self.surfaces {
            if let Some(object) = &surface.scaling.fractional {
                object.preferred_scale(surface.output_scale(self.scale).units_120());
            }
        }
    }
}
