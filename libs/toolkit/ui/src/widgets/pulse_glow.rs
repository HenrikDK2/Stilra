use crate::{Painter, Rect, Theme};
use std::time::Duration;

const PERIOD: Duration = Duration::from_millis(800);
const OUTSET: i32 = 2;

/// A theme-accent ring around an icon, sampled by its caller on frame callbacks.
///
/// ```
/// use std::time::Duration;
/// use stilra_ui::{Rect, widgets::PulseGlow};
///
/// let icon = Rect::new(8, 8, 32, 32);
/// let glow = PulseGlow::sample(Duration::from_millis(200));
/// let damage = PulseGlow::bounds(icon);
/// # let _ = (glow, damage);
/// ```
pub struct PulseGlow(u8);

impl PulseGlow {
    /// Bounds of the painted pixels, in the same coordinates as the icon.
    pub fn bounds(icon: Rect) -> Rect {
        Rect::new(
            icon.x - OUTSET,
            icon.y - OUTSET,
            icon.width + 2 * OUTSET,
            icon.height + 2 * OUTSET,
        )
    }

    /// Sample the repeating pulse at the animation's elapsed time.
    pub fn sample(elapsed: Duration) -> Self {
        let cycle = (elapsed.as_secs_f32() / PERIOD.as_secs_f32()).fract();
        let strength = 80.0 + 145.0 * (1.0 - (cycle * 2.0 - 1.0).abs());

        Self(strength.round() as u8)
    }

    /// Fade from this sample to clear over the given duration.
    pub fn fade(self, elapsed: Duration, duration: Duration) -> Self {
        if elapsed >= duration {
            return Self(0);
        }

        let remaining = 1.0 - elapsed.as_secs_f32() / duration.as_secs_f32();

        Self((f32::from(self.0) * remaining).round() as u8)
    }

    pub fn paint(self, painter: &mut Painter<'_>, icon: Rect, theme: &Theme) {
        if self.0 != 0 {
            let mut accent = theme.accent;
            accent.alpha = self.0;
            painter.ring(Self::bounds(icon), 8, OUTSET, accent);
        }
    }
}
