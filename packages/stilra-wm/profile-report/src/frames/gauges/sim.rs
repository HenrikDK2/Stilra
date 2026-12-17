//! The simulated display (`--kms-fake clock` with a GPU model): how far ahead of its target
//! vblank each frame started rendering, and the frames the host rendered slower than the model.

use std::io::{self, Write};

use stilra_trace::profile::Sample;

use super::{optional, percentile};

#[derive(Default)]
pub(super) struct Sim {
    /// Sorted render-start slack: target vblank minus render start, per simulated frame.
    slack: Vec<u64>,
    host_late: u64,
}

impl Sim {
    /// `sim-gpu-frame` is `[sequence, render start, simulated fence, target vblank]`.
    pub(super) fn resolve(samples: &[Sample]) -> Self {
        let mut sim = Self::default();

        for sample in samples {
            if sample.name == "sim-gpu-frame" {
                let [_, start, _, target] = sample.args;
                sim.slack.push(target.saturating_sub(start));
            } else if sample.name == "sim-gpu-late" {
                sim.host_late += 1;
            }
        }

        sim.slack.sort_unstable();
        sim
    }

    pub(super) fn frames(&self) -> usize {
        self.slack.len()
    }

    /// `},"simulated_display":{...`, left open like the `frame_pacing` object before it.
    pub(super) fn write(&self, out: &mut impl Write) -> io::Result<()> {
        write!(
            out,
            r#"}},"simulated_display":{{"frames":{},"host_late_frames":{},"render_start_slack":{{"p50_ns":"#,
            self.slack.len(),
            self.host_late
        )?;
        optional(out, percentile(&self.slack, 0.5))?;
        out.write_all(br#","p01_ns":"#)?;
        optional(out, percentile(&self.slack, 0.01))?;
        out.write_all(b"}")
    }
}
