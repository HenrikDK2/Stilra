//! The monotonic clock shared with the bench children.

use crate::common::Result;
use std::time::Instant;

/// `CLOCK_MONOTONIC` in nanoseconds, the clock the bench children stamp events with.
///
/// `Instant` is `CLOCK_MONOTONIC` on Linux but opaque; its Debug form carries the raw
/// seconds and nanoseconds (`tv_sec`/`tv_nsec`; `secs`/`nanos` since late-2026 nightlies), the
/// only way to read it without unsafe code or a crate.
pub fn clock_ns() -> Result<i64> {
    parse_instant(&format!("{:?}", Instant::now()))
}

fn parse_instant(text: &str) -> Result<i64> {
    let number = |key: &str| -> Result<i64> {
        let rest = text
            .split(key)
            .nth(1)
            .ok_or_else(|| format!("clock: no {key} in {text}"))?;
        let digits: String = rest
            .trim_start_matches([':', ' '])
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();

        digits
            .parse()
            .map_err(|_| format!("clock: bad {key} in {text}"))
    };

    let (secs, nanos) = if text.contains("tv_sec") {
        ("tv_sec", "tv_nsec")
    } else {
        ("secs", "nanos")
    };
    Ok(number(secs)? * 1_000_000_000 + number(nanos)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instant_debug_form_is_parsed() {
        assert_eq!(
            parse_instant("Instant { tv_sec: 12, tv_nsec: 345 }").unwrap(),
            12_000_000_345
        );
        assert_eq!(
            parse_instant("Instant { secs: 12, nanos: 345 }").unwrap(),
            12_000_000_345
        );
        assert!(parse_instant("nope").is_err());
    }

    #[test]
    fn clock_is_monotonic_and_plausible() {
        let (a, b) = (clock_ns().unwrap(), clock_ns().unwrap());
        assert!(b >= a && a > 0);
        let uptime: f64 = std::fs::read_to_string("/proc/uptime")
            .unwrap()
            .split(' ')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!((a as f64 / 1e9 - uptime).abs() < 3600.0 * 24.0 * 365.0);
    }
}
