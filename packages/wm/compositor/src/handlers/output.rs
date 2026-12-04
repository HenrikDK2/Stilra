use super::*;
pub fn register(d: &DisplayHandle, refresh_mhz: i32) {
    d.create_global::<State, wl_output::WlOutput, _>(4, refresh_mhz);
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
        let out = init.init(new, ());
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
            out.scale(1);
            out.done()
        }

        s.panel.output_enter(&out);
        s.outputs.push(out);
        s.foreign.changed();
    }
}
requests!(wl_output::WlOutput);
