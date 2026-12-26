//! Disk segment pruning and bounded dump replay for whole-session recordings.
use super::{DECODE_BUDGET, SHARED, Sample, State, active, segment};
use std::{fs, io, path::Path};

pub(super) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use io::Write;
    stilra_os_api::AtomicWrite::private(path).write_with(|file| file.write_all(bytes))
}

/// Drop the oldest segments over `cap` and leave a marker the report shows.
pub(super) fn prune(state: &mut State, cap: u64) -> io::Result<()> {
    while state.disk_bytes > cap && state.segments.len() > 1 {
        fs::remove_file(&state.segments[0].path)?;
        let segment = state.segments.remove(0);

        state.disk_bytes -= segment.bytes;
        state.pruned_segments += 1;
        state.pruned_bytes += segment.bytes;
        state.pruned_before_ns = state.pruned_before_ns.max(segment.last_ns);
        state.marker_dirty = true;
    }

    if state.marker_dirty {
        let marker = format!(
            "{{\"pruned_segments\":{},\"pruned_bytes\":{},\"pruned_before_ns\":{},\
             \"cap_bytes\":{cap}}}\n",
            state.pruned_segments, state.pruned_bytes, state.pruned_before_ns
        );
        write_atomic(&state.dir.join("pruned.json"), marker.as_bytes())?;
        state.marker_dirty = false;
    }
    Ok(())
}

/// Capture the queue, file identities and losses under one lock before the worker runs.
#[derive(Default)]
pub(in crate::profile::recorder) struct Replay {
    blocks: Vec<std::sync::Arc<Vec<Sample>>>,
    segments: Vec<super::Segment>,
}

pub(in crate::profile::recorder) fn replay() -> (Replay, usize) {
    let Some(shared) = SHARED.get().filter(|_| active()) else {
        return Default::default();
    };
    let state = shared.state.lock().unwrap();
    (
        Replay {
            blocks: state.blocks.clone(),
            segments: state.segments.clone(),
        },
        state.dropped_samples as usize,
    )
}

/// Merge queued blocks and recent segments directly into the dump's sample storage.
pub(in crate::profile::recorder) fn append_to(
    Replay { blocks, segments }: Replay,
    samples: &mut Vec<Sample>,
    window: &std::ops::Range<u64>,
) -> usize {
    let queued = blocks
        .iter()
        .flat_map(|block| block.iter().copied())
        .filter(|sample| window.contains(&sample.timestamp_ns));
    let recent = segments
        .iter()
        .rev()
        .filter(|info| info.last_ns >= window.start);

    // Reserve whole segments together using the writer's in-memory counts, capped
    // to the remaining decode budget so an oversized segment cannot over-reserve.
    let mut expected = 0usize;
    let mut reserve = queued.clone().count();
    for info in recent.clone() {
        if expected >= DECODE_BUDGET {
            break;
        }
        let budget_left = DECODE_BUDGET.saturating_sub(expected);
        expected += info.samples;
        if info.first_ns >= window.start && info.last_ns < window.end {
            reserve += info.samples.min(budget_left);
        }
    }
    if reserve > 0 {
        samples.reserve_exact(reserve);
    }
    samples.extend(queued);
    drop(blocks);

    let mut missing = 0usize;
    let mut decoded = 0;
    for info in recent {
        if decoded >= DECODE_BUDGET {
            break;
        }

        let block = match read_segment(info) {
            Ok(block) => block,
            Err(error) => {
                eprintln!("profile segment {}: {error}", info.path.display());
                missing = missing.saturating_add(info.samples);
                continue;
            }
        };
        // PERF: cap each decoded segment to remaining DECODE_BUDGET so dumps never overshoot.
        let budget_left = DECODE_BUDGET.saturating_sub(decoded);
        let tail = &block[block.len().saturating_sub(budget_left)..];
        decoded += tail.len();
        super::super::pending::append_window(samples, tail, window);
    }
    missing
}

pub(super) fn read_segment(info: &super::Segment) -> io::Result<Vec<Sample>> {
    use io::Read;
    let mut bytes = Vec::new();
    stilra_sys::fs::open_regular(&info.path)?
        .take(info.bytes + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != info.bytes {
        return Err(io::Error::other("segment length changed"));
    }

    segment::decode(&bytes)
        .filter(|samples| samples.len() == info.samples)
        .ok_or_else(|| io::Error::other("invalid profile segment"))
}
