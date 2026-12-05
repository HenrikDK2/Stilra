use super::*;
use wayland_protocols::xdg::xdg_output::zv1::server::{
    zxdg_output_manager_v1 as xdg_output_manager, zxdg_output_v1 as xdg_output,
};

pub(crate) type XdgOutput = xdg_output::ZxdgOutputV1;

pub fn register(d: &DisplayHandle, refresh_mhz: i32) {
    d.create_global::<State, wl_output::WlOutput, _>(4, refresh_mhz);
    d.create_global::<State, xdg_output_manager::ZxdgOutputManagerV1, _>(3, ());
}

impl GlobalDispatch<wl_output::WlOutput, i32> for State {
    fn bind(
        s: &mut State,
        _: &DisplayHandle,
        _: &Client,
        new: New<wl_output::WlOutput>,
        refresh: &i32,
        init: &mut DataInit<'_, State>,
    ) {
        let out = init.init(new, *refresh);
        out.geometry(
            0,
            0,
            s.w * 254 / 960,
            s.h * 254 / 960,
            wl_output::Subpixel::Unknown,
            "wm".into(),
            "Phase 1".into(),
            wl_output::Transform::Normal,
        );
        out.mode(
            wl_output::Mode::Current | wl_output::Mode::Preferred,
            s.w,
            s.h,
            *refresh,
        );

        if out.version() >= 4 {
            out.name("WM-1".into());
            out.description("wm output".into())
        }

        if out.version() >= 2 {
            out.scale(s.scale.integer_ceil());
            out.done()
        }

        s.panel.output_enter(&out);
        s.outputs.push(out);
        s.foreign.changed();
    }
}
requests!(wl_output::WlOutput, i32, |_s, _obj, _req, _ud, _init| {});

global!(xdg_output_manager::ZxdgOutputManagerV1);

requests!(
    xdg_output_manager::ZxdgOutputManagerV1,
    (),
    |state, _manager, req, _data, init| {
        let xdg_output_manager::Request::GetXdgOutput { id, output } = req else {
            return;
        };

        let object = init.init(id, output);
        send_xdg_output(state, &object);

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

/// Logical position and size, plus name and description on version 2.
fn send_xdg_output(state: &State, object: &xdg_output::ZxdgOutputV1) {
    let (width, height) = state.logical_size();
    object.logical_position(0, 0);
    object.logical_size(width, height);

    if object.version() == 2 {
        object.name("WM-1".into());
        object.description("wm output".into());
    }
}

impl State {
    /// Resends output scale, mode and logical size after the scale changed,
    /// then the preferred scale of every surface.
    pub fn announce_scale(&mut self) {
        self.xdg_outputs.retain(Resource::is_alive);
        self.outputs.retain(Resource::is_alive);

        for output in &self.outputs {
            let refresh = output.data::<i32>().copied().unwrap_or(60_000);
            output.mode(
                wl_output::Mode::Current | wl_output::Mode::Preferred,
                self.w,
                self.h,
                refresh,
            );

            if output.version() >= 2 {
                output.scale(self.scale.integer_ceil());
            }
        }

        for object in &self.xdg_outputs {
            send_xdg_output(self, object);

            if object.version() < 3 {
                object.done();
            }
        }

        for output in &self.outputs {
            if output.version() >= 2 {
                output.done();
            }
        }

        let preferred = self.scale.units_120();

        for surface in &self.surfaces {
            if let Some(object) = &surface.scaling.fractional {
                object.preferred_scale(preferred);
            }
        }
    }
}
