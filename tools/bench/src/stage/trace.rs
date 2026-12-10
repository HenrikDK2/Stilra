//! Compositor trace helpers and the monotonic clock shared with the bench children.

use super::session::{TraceEvent, WARMUP};
use crate::common::Result;
use std::time::Instant;

/// `CLOCK_MONOTONIC` in nanoseconds, the clock the bench children stamp events with.
///
/// `Instant` is `CLOCK_MONOTONIC` on Linux but opaque; its Debug form carries the raw
/// `tv_sec`/`tv_nsec` pair, which is the only way to read it without unsafe code or a crate.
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

    Ok(number("tv_sec")? * 1_000_000_000 + number("tv_nsec")?)
}

/// Stamp of the first `name` event in `[low, high)` (or `[low, high]` when `include_high`).
pub fn first_event_stamp(
    trace: &[TraceEvent],
    name: &str,
    low: i64,
    high: Option<i64>,
    include_high: bool,
) -> Result<i64> {
    trace
        .iter()
        .find(|e| {
            let below = match high {
                None => true,
                Some(h) if include_high => e.stamp <= h,
                Some(h) => e.stamp < h,
            };

            e.name == name && low <= e.stamp && below
        })
        .map(|e| e.stamp)
        .ok_or_else(|| format!("no {name} event in the span"))
}

/// Latency from each start stamp to the next frame; spans end at the next start.
pub fn frames(trace: &[TraceEvent], starts: &[i64], end: Option<i64>) -> Result<Vec<f64>> {
    let end = end.unwrap_or_else(|| trace.last().map_or(0, |e| e.stamp) + 1);
    let mut samples = Vec::new();

    for (index, begin) in starts.iter().enumerate() {
        let limit = starts.get(index + 1).copied().unwrap_or(end);
        samples
            .push((first_event_stamp(trace, "frame", *begin, Some(limit), false)? - begin) as f64);
    }

    Ok(samples.split_off(WARMUP.min(samples.len())))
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

    #[test]
    fn frames_use_the_next_frame_per_start() {
        let event = |stamp, name: &str| TraceEvent {
            stamp,
            name: name.into(),
            arg: String::new(),
        };

        let trace = [
            event(15, "frame"),
            event(25, "frame"),
            event(35, "frame"),
            event(45, "frame"),
            event(55, "frame"),
            event(65, "frame"),
            event(75, "frame"),
        ];
        let starts = [10, 20, 30, 40, 50, 60];
        assert_eq!(frames(&trace, &starts, Some(70)).unwrap(), [5.0, 5.0]);
    }
}
