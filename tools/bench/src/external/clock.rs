//! CLOCK_MONOTONIC in nanoseconds: the clock of the compositor's trace stamps.

use std::time::{Duration, Instant};

/// std keeps `Instant` opaque, but its debug text carries the timespec.
pub fn monotonic_ns() -> u64 {
    let text = format!("{:?}", Instant::now());
    let field = |name: &str| -> u64 {
        text.split(name)
            .nth(1)
            .and_then(|rest| {
                rest.trim_start_matches(": ")
                    .split(|c: char| !c.is_ascii_digit())
                    .next()
            })
            .and_then(|digits| digits.parse().ok())
            .unwrap_or(0)
    };

    field("tv_sec") * 1_000_000_000 + field("tv_nsec")
}

/// Sleep until `deadline` (monotonic ns) unless it has passed.
pub fn sleep_until(deadline: u64) {
    let now = monotonic_ns();

    if deadline > now {
        std::thread::sleep(Duration::from_nanos(deadline - now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_advances() {
        let first = monotonic_ns();
        sleep_until(first + 2_000_000);

        assert!(first > 0 && monotonic_ns() >= first + 2_000_000);
    }
}
