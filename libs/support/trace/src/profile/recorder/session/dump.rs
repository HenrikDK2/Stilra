//! Disk segment pruning and bounded dump replay for whole-session recordings.
use super::{DECODE_BUDGET, SHARED, Sample, State, active, segment};
use std::{fs, io, path::Path};

pub(super) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, bytes)?;

    fs::rename(&temporary, path)
}

/// Drop the oldest segments over `cap` and leave a marker the report shows.
pub(super) fn prune(state: &mut State, cap: u64) {
    let mut pruned = false;

    while state.disk_bytes > cap && state.segments.len() > 1 {
        let segment = state.segments.remove(0);
        let _ = fs::remove_file(&segment.path);
        state.disk_bytes -= segment.bytes;
        state.pruned_segments += 1;
        state.pruned_bytes += segment.bytes;
        state.pruned_before_ns = state.pruned_before_ns.max(segment.last_ns);
        pruned = true;
    }

    if pruned {
        let marker = format!(
            "{{\"pruned_segments\":{},\"pruned_bytes\":{},\"pruned_before_ns\":{},\
             \"cap_bytes\":{cap}}}\n",
            state.pruned_segments, state.pruned_bytes, state.pruned_before_ns
        );
        let _ = write_atomic(&state.dir.join("pruned.json"), marker.as_bytes());
    }
}

/// Merge queued blocks and recent segments directly into the dump's sample storage.
pub(in crate::profile::recorder) fn append_to(
    samples: &mut Vec<Sample>,
    window: &std::ops::Range<u64>,
) {
    let Some(shared) = SHARED.get().filter(|_| active()) else {
        return;
    };

    let (blocks, segments) = {
        let state = shared.state.lock().unwrap();
        (state.blocks.clone(), state.segments.clone())
    };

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

    let mut decoded = 0;
    for info in recent {
        if decoded >= DECODE_BUDGET {
            break;
        }

        let Some(block) = fs::read(&info.path)
            .ok()
            .and_then(|file| segment::decode(&file))
        else {
            continue;
        };
        // PERF: cap each decoded segment to remaining DECODE_BUDGET so dumps never overshoot.
        let budget_left = DECODE_BUDGET.saturating_sub(decoded);
        let tail = &block[block.len().saturating_sub(budget_left)..];
        decoded += tail.len();
        super::super::pending::append_window(samples, tail, window);
    }
}
