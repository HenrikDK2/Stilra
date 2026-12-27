//! The wrong-password shake: a decaying sideways wobble of the password field.

/// Length of the shake and the time between its frames.
pub const DURATION_NS: u64 = 380_000_000;
pub const FRAME_NS: u64 = 16_000_000;

/// Swings per shake and the first swing's width in logical pixels.
const SWINGS: f32 = 3.5;
const AMPLITUDE: f32 = 12.0;

/// Horizontal offset `now` nanoseconds into a shake that began at `started`;
/// `None` once the shake is over. The swings settle softly rather than stop.
///
/// ```
/// use stilra_lock_screen::shake;
/// assert!(shake::offset(0, 50_000_000).is_some());
/// assert!(shake::offset(0, shake::DURATION_NS).is_none());
/// ```
pub fn offset(started: u64, now: u64) -> Option<i32> {
    scaled_offset(started, now, DURATION_NS)
}

pub(crate) fn scaled_offset(started: u64, now: u64, duration: u64) -> Option<i32> {
    let elapsed = now.saturating_sub(started);
    if elapsed >= duration {
        return None;
    }

    let progress = elapsed as f32 / duration as f32;
    let swing = (progress * SWINGS * std::f32::consts::TAU).sin();
    let decay = (1.0 - progress).powi(2);

    Some((decay * AMPLITUDE * swing).round() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swings_both_ways_decay_and_end() {
        let samples: Vec<i32> = (0..24)
            .filter_map(|step| offset(0, step * FRAME_NS))
            .collect();
        assert!(samples.iter().any(|&x| x > 4) && samples.iter().any(|&x| x < -4));
        let last = samples.last().copied().unwrap_or(0);
        assert!(last.abs() <= 1);
        assert_eq!(offset(0, DURATION_NS), None);
        assert_eq!(offset(10, 10), Some(0));
    }
}
