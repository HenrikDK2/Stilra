//! Private-lane collection, window filtering, and event sorting for pending snapshots.
use super::super::{Lane, Sample};

// Long ordered runs merge cheaply. Frequent backwards timestamps (nested
// spans) instead move entire 88-byte events repeatedly. In large captures
// sample four blocks for disorder and sort compact timestamp/index pairs
// above ~1.6% reversals. Both paths preserve input order at equal times.
pub(super) fn sort_events(samples: &mut [Sample]) {
    let time = |sample: &Sample| sample.timestamp_ns;
    if samples.len() >= 16_384
        && samples
            .chunks_exact(samples.len() / 4)
            .flat_map(|chunk| chunk[..256].windows(2))
            .filter(|pair| time(&pair[1]) < time(&pair[0]))
            .take(16)
            .count()
            == 16
    {
        samples.sort_by_cached_key(time);
    } else {
        samples.sort_by_key(time);
    }
}

// Earlier pending dumps already copied the private lanes. Shared lanes must
// remain readable for their workers in finish().
pub(super) fn take_private(lanes: &mut [Lane], window: std::ops::Range<u64>) -> Vec<Sample> {
    let mut samples = Vec::new();

    for lane in lanes {
        let mut events = lane.samples.take_vec();
        let tail = events.len();
        lane.drain_frozen(&mut events);
        events.rotate_left(tail);
        if samples.is_empty() {
            samples = events;
        } else {
            samples.reserve_exact(events.len());
            samples.append(&mut events);
        }
    }

    samples.retain(|sample| window.contains(&sample.timestamp_ns));
    samples
}

pub(in crate::profile::recorder) fn append_window(
    samples: &mut Vec<Sample>,
    source: &[Sample],
    window: &std::ops::Range<u64>,
) {
    let retained = source
        .iter()
        .filter(|sample| window.contains(&sample.timestamp_ns))
        .copied();
    // Filtering has no exact size hint. Reserve before extending so even a small
    // worker tail cannot double a nearly full, large private-lane copy.
    if source.len() > samples.capacity() - samples.len() {
        samples.reserve_exact(retained.clone().count());
    }
    samples.extend(retained);
}

pub(super) fn copy_private(
    lanes: &[Lane],
    window: &std::ops::Range<u64>,
    defer_filter: bool,
) -> Vec<Sample> {
    let kept = |at: u64| defer_filter || window.contains(&at);

    // A cutoff just after recording began still copies almost the entire ring.
    // Bound that allocation too, and leave one slot for the dump's own interval.
    let count = lanes
        .iter()
        .map(|lane| lane.samples.count_where(kept))
        .sum::<usize>();
    let mut samples = Vec::with_capacity(count + 1);
    for lane in lanes {
        lane.samples.append_where(&mut samples, kept);
    }

    samples
}
