//! Whether a surface was missing from the frames when one of its commits arrived.

use std::collections::{HashMap, HashSet};

use stilra_trace::profile::Sample;

/// Frames per output with the surfaces each one listed.
#[derive(Default)]
pub(super) struct Visibility {
    frames: HashMap<u64, Vec<(u64, u64)>>,
    listed: HashSet<(u64, u64, u64)>,
    first_listed: HashMap<(u64, u64), u64>,
}

impl Visibility {
    pub(super) fn observe(&mut self, sample: &Sample) {
        match sample.name {
            "output-frame" => self
                .frames
                .entry(sample.args[1])
                .or_default()
                .push((sample.timestamp_ns, sample.args[0])),
            "frame-surface" => {
                let [frame, output, surface, _] = sample.args;
                self.listed.insert((frame, output, surface));
                let first = self
                    .first_listed
                    .entry((surface, output))
                    .or_insert(sample.timestamp_ns);
                *first = (*first).min(sample.timestamp_ns);
            }
            _ => {}
        }
    }

    /// A commit received after the surface had appeared in frames, while the last earlier frame
    /// on `output` left it out (hidden or occluded). A surface's first commit never counts.
    pub(super) fn hidden(&self, surface: u64, output: u64, received: u64) -> bool {
        let Some(&first) = self.first_listed.get(&(surface, output)) else {
            return false;
        };
        let Some(frames) = self.frames.get(&output) else {
            return false;
        };
        let before = frames.partition_point(|&(time, _)| time < received);

        first < received
            && before
                .checked_sub(1)
                .is_some_and(|last| !self.listed.contains(&(frames[last].1, output, surface)))
    }
}
