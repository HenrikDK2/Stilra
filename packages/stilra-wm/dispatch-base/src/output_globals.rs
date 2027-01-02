//! `wl_output` and `zxdg_output_manager_v1`, and the output id a bound `wl_output` carries.
use crate::State;
use crate::user_data::Data;
use wayland_protocols::xdg::xdg_output::zv1::server::{
    zxdg_output_manager_v1 as xdg_output_manager, zxdg_output_v1 as xdg_output,
};
use wayland_server::protocol::wl_output;
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource};
use wm_links::contracts::OutputGlobalsState as _;
use wm_output::outputs::Output;
use wm_shell_model::panel::Panel;
use wm_window::surface_outputs::SurfaceOutputsState as _;

/// The data of a `wl_output` global and of its bound objects: the output's id.
pub struct OutputGlobal(pub u32);

unbound!(OutputGlobal);

/// Output id carried by a `wl_output` object; 0 for foreign objects.
#[inline]
pub fn output_id(object: &wl_output::WlOutput) -> u32 {
    object.data::<OutputGlobal>().map_or(0, |d| d.0)
}

/// Offers a newly bound output to the panel's workspace groups that show it.
fn panel_output_enter(panel: &mut Panel, out: &wl_output::WlOutput) {
    for sub in &mut panel.groups {
        if let Some(group) = sub.groups.iter_mut().find(|group| {
            group.id == output_id(out)
                && group.handle.is_alive()
                && group.handle.id().same_client_as(&out.id())
        }) {
            group.handle.output_enter(out);
            group.outputs.push(out.clone());
            sub.manager.done();
        }
    }
}

/// Most `wl_output` or `zxdg_output_v1` objects one client may hold at once.
pub const MAX_OUTPUTS_PER_CLIENT: usize = 64;

/// Registers the xdg-output manager and one `wl_output` global per output.
pub fn register(display: &DisplayHandle, state: &mut State) {
    display.create_global::<State, xdg_output_manager::ZxdgOutputManagerV1, _>(3, Data(()));

    for index in 0..state.outputs.len() {
        register_output(state, display, index);
    }
}

impl GlobalDispatch<wl_output::WlOutput, OutputGlobal> for State {
    fn bind(
        state: &mut State,
        _: &DisplayHandle,
        _: &Client,
        new: New<wl_output::WlOutput>,
        id: &OutputGlobal,
        init: &mut DataInit<'_, State>,
    ) {
        let out = init.init(new, OutputGlobal(id.0));

        state.displays.wl.retain(Resource::is_alive);
        let count = state
            .displays
            .wl
            .iter()
            .filter(|known| known.id().same_client_as(&out.id()))
            .count();
        if count >= MAX_OUTPUTS_PER_CLIENT {
            out.post_error(0u32, "too many wl_output binds");
            return;
        }

        // A client can bind a global the compositor removed a moment ago.
        let Some(output) = state.outputs.iter().find(|output| output.id == id.0) else {
            return;
        };

        let client_output = client_output(state, output, &out);
        send_geometry(output, &out, client_output.position);
        send_mode(output, &out);

        if out.version() >= 4 {
            out.name(output.name.clone());
            out.description(output.public_description().to_owned());
        }

        if out.version() >= 2 {
            out.scale(client_output.scale.integer_ceil());
            out.done()
        }

        panel_output_enter(&mut state.panel, &out);
        state.enter_bound_output(&out, output_id);
        state.displays.wl.push(out);
        state.shell.foreign.changed();
    }
}
tracked_requests!(
    wl_output::WlOutput,
    OutputGlobal,
    |_s, _obj, _req, _ud, _init| {}
);

/// Logical position and physical size in millimeters at 96 dpi.
fn send_geometry(output: &Output, object: &wl_output::WlOutput, (x, y): (i32, i32)) {
    let (width, height) = output.native_size();
    object.geometry(
        x,
        y,
        width * 254 / 960,
        height * 254 / 960,
        wl_output::Subpixel::Unknown,
        "wm".into(),
        "Phase 1".into(),
        wl_output::Transform::try_from(output.transform as u32)
            .expect("output transforms are wl_output transforms"),
    );
}

struct ClientOutput {
    position: (i32, i32),
    size: (i32, i32),
    scale: wm_output::scale::Scale,
}

/// Xwayland has one root coordinate space spanning the packed canvas.
fn client_output(state: &State, output: &Output, object: &wl_output::WlOutput) -> ClientOutput {
    if object
        .client()
        .is_some_and(|client| client.get_data::<wm_seat_model::peer::Peer>().is_some())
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
    let (width, height) = output.native_size();
    object.mode(
        wl_output::Mode::Current | wl_output::Mode::Preferred,
        width,
        height,
        output.refresh_mhz,
    );
}

global!(xdg_output_manager::ZxdgOutputManagerV1);

requests!(
    xdg_output_manager::ZxdgOutputManagerV1,
    Data<()>,
    |state, manager, req, _data, init| {
        let xdg_output_manager::Request::GetXdgOutput { id, output } = req else {
            return;
        };

        let object = init.init(id, Data(output));
        state.displays.xdg.retain(Resource::is_alive);
        let count = state
            .displays
            .xdg
            .iter()
            .filter(|known| known.id().same_client_as(&object.id()))
            .count();
        if count >= MAX_OUTPUTS_PER_CLIENT {
            manager.post_error(0u32, "too many xdg outputs");
            return;
        }

        send_xdg_output(state, &object, true);

        // Version 3 drops xdg_output.done; wl_output.done ends the batch.
        if object.version() < 3 {
            object.done();
        } else if let Some(output) = object.data::<Data<wl_output::WlOutput>>()
            && output.version() >= 2
        {
            output.done();
        }

        state.displays.xdg.push(object);
    }
);

impl Dispatch<xdg_output::ZxdgOutputV1, Data<wl_output::WlOutput>> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &xdg_output::ZxdgOutputV1,
        req: xdg_output::Request,
        data: &Data<wl_output::WlOutput>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        crate::pending::note(state, object, data, req.opcode());
        if let xdg_output::Request::Destroy = req {
            state.displays.xdg.retain(|known| known != object);
        }
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        object: &xdg_output::ZxdgOutputV1,
        _: &Data<wl_output::WlOutput>,
    ) {
        state.displays.xdg.retain(|known| known != object);
    }
}

/// Logical position and size, plus stable metadata on the first batch.
fn send_xdg_output(state: &State, object: &xdg_output::ZxdgOutputV1, initial: bool) {
    let Some(wl) = object.data::<Data<wl_output::WlOutput>>() else {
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
        object.description(output.public_description().to_owned());
    }
}

/// Creates the `wl_output` global of output `index`.
pub fn register_output(state: &mut State, display: &DisplayHandle, index: usize) {
    let id = state.outputs[index].id;
    let global = display.create_global::<State, wl_output::WlOutput, _>(4, OutputGlobal(id));
    state.outputs[index].global = Some(global);
}

/// Resends output geometry, scale, mode and logical size after the
/// layout or a scale changed. Surfaces get their preferred scale on the
/// next arrange (`State::assign_surface_scales`).
pub fn announce_scale(state: &mut State) {
    state.displays.xdg.retain(Resource::is_alive);
    state.displays.wl.retain(Resource::is_alive);

    for object in &state.displays.wl {
        let Some(output) = state.output_by_id(output_id(object)) else {
            continue;
        };

        let client_output = client_output(state, output, object);
        send_geometry(output, object, client_output.position);
        send_mode(output, object);

        if object.version() >= 2 {
            object.scale(client_output.scale.integer_ceil());
        }
    }

    for object in &state.displays.xdg {
        send_xdg_output(state, object, false);

        if object.version() < 3 {
            object.done();
        }
    }

    for output in &state.displays.wl {
        if output.version() >= 2 {
            output.done();
        }
    }
}
