//! The wrong-password shake: a decaying sideways wobble of the password field.

/// Length of the shake and the time between its frames.
pub const DURATION_NS: u64 = 450_000_000;
pub const FRAME_NS: u64 = 16_000_000;

/// Wobbles per shake and the first swing's width in logical pixels.
const WOBBLES: f32 = 6.0;
const AMPLITUDE: f32 = 14.0;

/// Horizontal offset `now` nanoseconds into a shake that began at `started`;
/// `None` once the shake is over.
pub fn offset(started: u64, now: u64) -> Option<i32> {
    let progress = now.saturating_sub(started) as f32 / DURATION_NS as f32;

    if progress >= 1.0 {
        return None;
    }

    let swing = (progress * WOBBLES * std::f32::consts::TAU).sin();

    Some(((1.0 - progress) * AMPLITUDE * swing) as i32)
}
