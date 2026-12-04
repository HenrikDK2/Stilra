use super::*;
global!(wl_output::WlOutput, |s, out| {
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
        60000,
    );
    if out.version() >= 4 {
        out.name("WM-1".into());
        out.description("wm output".into())
    }
    if out.version() >= 2 {
        out.scale(1);
        out.done()
    }
    s.outputs.push(out);
});
requests!(wl_output::WlOutput);
