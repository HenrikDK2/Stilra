//! Darkness of the screen while the dim stage holds, and the fade towards it.

/// Darkness of the dim stage out of 255.
const DIM_ALPHA: u8 = 160;

/// Darkness the dim stage fades to: `DIM_ALPHA`, or the number in the file named by the
/// fixture variable `WM_TEST_DIM_ALPHA`, so journeys can hold the veil at any level.
pub fn dim_alpha() -> u8 {
    stilra_sys::fixture_var!("WM_TEST_DIM_ALPHA")
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(DIM_ALPHA)
}

/// Duration of the dim fade at normal speed.
pub const DIM_FADE_NS: u64 = 600_000_000;

/// A darkness change running on the frame clock.
#[derive(Clone, Copy)]
struct Fade {
    from: u8,
    start_ns: u64,
    duration_ns: u64,
}

/// How dark the dim stage makes the screen.
#[derive(Default)]
pub struct Veil {
    /// Darkness shown now, 0 (clear) to 255 (black).
    alpha: u8,
    target: u8,
    fade: Option<Fade>,
}

impl Veil {
    /// The veil covers pixels now or is about to; compose paths that cannot darken must step aside.
    #[inline]
    pub fn active(&self) -> bool {
        self.alpha > 0 || self.target > 0
    }

    /// Darkness shown now, 0 (clear) to 255 (black).
    #[inline]
    pub fn alpha(&self) -> u8 {
        self.alpha
    }

    /// A fade is running and needs the frame clock.
    #[inline]
    pub fn fading(&self) -> bool {
        self.fade.is_some()
    }

    /// Jumps to `alpha`; returns whether the shown darkness changed.
    pub fn set(&mut self, alpha: u8) -> bool {
        self.fade = None;
        self.target = alpha;

        std::mem::replace(&mut self.alpha, alpha) != alpha
    }

    /// Starts a fade to `alpha` at frame time `now`.
    pub fn fade_to(&mut self, alpha: u8, now: u64, duration_ns: u64) {
        self.target = alpha;

        if duration_ns == 0 {
            self.set(alpha);
            return;
        }

        self.fade = Some(Fade {
            from: self.alpha,
            start_ns: now,
            duration_ns,
        });
    }

    /// Moves a running fade to the frame time `now`; returns whether the darkness changed.
    #[inline]
    pub fn advance(&mut self, now: u64) -> bool {
        let Some(fade) = self.fade else {
            return false;
        };

        let progress = now.saturating_sub(fade.start_ns) as f32 / fade.duration_ns as f32;

        if progress >= 1. {
            return self.set(self.target);
        }

        let from = f32::from(fade.from);
        let mixed = from + (f32::from(self.target) - from) * progress;
        let shown = mixed.round() as u8;

        std::mem::replace(&mut self.alpha, shown) != shown
    }
}
