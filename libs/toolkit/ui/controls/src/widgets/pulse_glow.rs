use crate::Theme;
use std::time::Duration;
use stilra_color::Rgba;

const LIFT: f32 = 4.0;

/// A tile's breathing fill and icon motion, sampled on frame callbacks.
///
/// ```
/// use std::time::Duration;
/// use stilra_ui_controls::{Theme, widgets::PulseGlow};
///
/// let theme = Theme::default();
/// let glow = PulseGlow::sample(Duration::from_millis(200));
/// let fill = glow.fill(theme.card, &theme);
/// let icon_y = glow.icon_y();
/// ```
pub struct PulseGlow {
    strength: f32,
    icon_y: i32,
}

impl PulseGlow {
    /// Duration of a complete lift, overshoot and return to rest.
    pub const PERIOD: Duration = Duration::from_millis(800);

    /// Sample the repeating pulse at the animation's elapsed time.
    pub fn sample(elapsed: Duration) -> Self {
        let cycle = (elapsed.as_secs_f32() / Self::PERIOD.as_secs_f32()).fract();
        let half_cycle = 1.0 - (cycle * 2.0 - 1.0).abs();
        let strength = half_cycle * half_cycle * (3.0 - 2.0 * half_cycle);

        let lift = if cycle < 0.5 {
            // Ease out from the baseline to the top of the bounce.
            1.0 - (1.0 - half_cycle).powi(3)
        } else {
            // Return past the baseline and ease back to rest.
            half_cycle * half_cycle * (3.5 * half_cycle - 2.5)
        };

        Self {
            strength,
            icon_y: (-LIFT * lift).round() as i32,
        }
    }

    /// End icon motion and fade the tint back to the tile's normal backing.
    pub fn fade(self, elapsed: Duration, duration: Duration) -> Self {
        let remaining = if elapsed >= duration {
            0.0
        } else {
            1.0 - elapsed.as_secs_f32() / duration.as_secs_f32()
        };

        Self {
            strength: self.strength * remaining,
            icon_y: 0,
        }
    }

    /// One backing color, interpolated in premultiplied space over the rail.
    pub fn fill(&self, backing: Rgba, theme: &Theme) -> Rgba {
        let accent = theme.soft;
        let base_alpha = f32::from(backing.alpha) * (1.0 - self.strength);
        let accent_alpha = f32::from(accent.alpha) * self.strength;
        let alpha = base_alpha + accent_alpha;

        if alpha == 0.0 {
            return backing;
        }

        let mut fill = backing.lerp(accent, accent_alpha / alpha);
        fill.alpha = alpha.round() as u8;

        fill
    }

    /// Vertical icon displacement in logical pixels relative to its resting slot.
    pub fn icon_y(&self) -> i32 {
        self.icon_y
    }
}
