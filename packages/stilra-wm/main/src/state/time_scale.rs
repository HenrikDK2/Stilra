use super::State;

impl State {
    /// Speeds up every product timeout by `scale` (`WM_TEST_TIME_SCALE`).
    pub fn set_time_scale(&mut self, scale: u32) {
        self.diagnostics.time_scale = scale;
        self.overlays.bell.duration_ns /= u64::from(scale);
        self.overlays.notice.duration_ns /= u64::from(scale);
        self.shell.activation.set_time_scale(scale);
        self.render.anim.set_time_scale(scale);
        self.render.night.set_time_scale(scale);
        self.session.idle.set_time_scale(scale);
    }
}
