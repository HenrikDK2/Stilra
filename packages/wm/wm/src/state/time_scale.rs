use super::State;

impl State {
    /// Speeds up every product timeout by `scale` (`WM_TEST_TIME_SCALE`).
    pub fn set_time_scale(&mut self, scale: u32) {
        self.diagnostic_time_scale = scale;
        self.bell_flash.duration_ns /= u64::from(scale);
        self.notice.duration_ns /= u64::from(scale);
        self.activation.set_time_scale(scale);
        self.render.anim.set_time_scale(scale);
        self.render.night.set_time_scale(scale);
        self.idle.set_time_scale(scale);
    }
}
