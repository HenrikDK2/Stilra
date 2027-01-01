use super::State;

/// Test time scale; only the headless backend honors it.
pub(crate) fn for_backend(backend: &str) -> u32 {
    if backend == "headless" {
        stilra_os::time::scale()
    } else {
        1
    }
}

/// Time scale behaviour of the compositor.
pub trait TimeScaleState {
    /// Speeds up every product timeout by `scale` (`WM_TEST_TIME_SCALE`).
    fn set_time_scale(&mut self, scale: u32);
}

impl TimeScaleState for State {
    fn set_time_scale(&mut self, scale: u32) {
        self.diagnostics.time_scale = scale;
        self.overlays.bell.duration_ns /= u64::from(scale);
        self.overlays.notice.duration_ns /= u64::from(scale);
        self.shell.activation.set_time_scale(scale);
        self.render.anim.set_time_scale(scale);
        self.render.night.set_time_scale(scale);
        self.session.idle.set_time_scale(scale);
    }
}
