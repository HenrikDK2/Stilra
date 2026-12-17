/// Feel constants. Defaults are justified in the [module docs](super).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    /// False under reduced motion: wheel, keys and reveal jump, and there is no fling.
    pub animate: bool,
    /// Pixels per wheel notch before acceleration.
    pub notch: f64,
    /// Spring stiffness, 1/s. Higher settles sooner.
    pub omega: f64,
    /// Seconds within which same-direction notches build a streak.
    pub flywheel_window: f64,
    /// Step multiplier gained per accumulated notch.
    pub flywheel_gain: f64,
    /// Largest step multiplier.
    pub flywheel_cap: f64,
    /// Fling friction, 1/s. Fling length is velocity / friction.
    pub friction: f64,
    /// Seconds of finger history that set the release velocity.
    pub velocity_window: f64,
    /// Seconds without finger motion before lifting cancels the fling.
    pub rest_cutoff: f64,
    /// Slowest release velocity that flings, px/s.
    pub fling_min: f64,
    /// Fastest fling, px/s.
    pub fling_max: f64,
    /// Speed below which motion ends, px/s.
    pub settle_speed: f64,
    /// Longest animated reveal. Farther goals first jump to this distance short of the goal,
    /// so Home/End on huge folders stay quick and do not repaint thousands of rows.
    pub max_travel: f64,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            animate: true,
            notch: 72.0,
            omega: 50.0,
            flywheel_window: 0.15,
            flywheel_gain: 0.25,
            flywheel_cap: 4.0,
            friction: 4.0,
            velocity_window: 0.1,
            rest_cutoff: 0.08,
            fling_min: 60.0,
            fling_max: 8000.0,
            settle_speed: 10.0,
            max_travel: 3000.0,
        }
    }
}

impl Tuning {
    /// Instant wheel, key and reveal jumps and no fling.
    pub fn reduced() -> Self {
        Self {
            animate: false,
            ..Self::default()
        }
    }
}
