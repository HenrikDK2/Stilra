//! Splits the time from GPU submit to presentation into disjoint parts.
use super::{Frame, FrameTimes, end, optional};
use std::io::{self, Write};

/// Parts of `presented - start`: client fence wait, the GPU's own time, slack before the
/// commit reached KMS, and the flip itself. Each boundary is clamped between its
/// predecessor and `presented`, so the parts always sum to the total.
pub(super) struct Breakdown {
    pub total: u64,
    pub client_wait: u64,
    pub gpu_own: u64,
    pub vblank_slack: u64,
    pub flip: u64,
}

impl Breakdown {
    pub(super) fn new(
        start: u64,
        client_signalled: Option<u64>,
        gpu_done: Option<u64>,
        commit_end: Option<u64>,
        presented: u64,
    ) -> Option<Self> {
        let total = presented.checked_sub(start)?;
        let step = |previous: u64, boundary: Option<u64>| {
            boundary.map_or(previous, |time| time.clamp(previous, presented))
        };
        let client = step(start, client_signalled);
        let gpu = step(client, gpu_done);
        let commit = step(gpu, commit_end);

        Some(Self {
            total,
            client_wait: client - start,
            gpu_own: gpu - client,
            vblank_slack: commit - gpu,
            flip: presented - commit,
        })
    }
}

impl Frame<'_> {
    pub(super) fn write_breakdown(
        &self,
        out: &mut impl Write,
        times: &FrameTimes,
        presented: Option<u64>,
    ) -> io::Result<()> {
        let start = self.gpu_submit.map(end).or(self.fence_start);
        let split = start.zip(presented).and_then(|(start, presented)| {
            Breakdown::new(
                start,
                self.client_wait,
                times.gpu_done,
                self.commits.iter().map(|event| end(event)).max(),
                presented,
            )
        });

        for (name, value) in [
            ("fence_flip_total_ns", split.as_ref().map(|s| s.total)),
            (
                "fence_client_wait_ns",
                split.as_ref().map(|s| s.client_wait),
            ),
            ("fence_gpu_own_ns", split.as_ref().map(|s| s.gpu_own)),
            (
                "fence_vblank_slack_ns",
                split.as_ref().map(|s| s.vblank_slack),
            ),
            ("fence_flip_ns", split.as_ref().map(|s| s.flip)),
        ] {
            write!(out, ",\"{name}\":")?;
            optional(out, value)?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn parts_sum_to_the_total() {
        let split = Breakdown::new(100, Some(140), Some(300), Some(320), 1_000).unwrap();
        assert_eq!(
            (
                split.client_wait,
                split.gpu_own,
                split.vblank_slack,
                split.flip
            ),
            (40, 160, 20, 680)
        );
        assert_eq!(
            split.client_wait + split.gpu_own + split.vblank_slack + split.flip,
            split.total
        );
    }

    #[test]
    fn out_of_order_or_missing_timestamps_still_sum() {
        // Client signalled before submit, commit before GPU done, GPU done after the flip.
        let split = Breakdown::new(500, Some(100), Some(2_000), Some(400), 1_000).unwrap();
        assert_eq!(split.client_wait, 0);
        assert_eq!(
            split.client_wait + split.gpu_own + split.vblank_slack + split.flip,
            split.total
        );
        let bare = Breakdown::new(500, None, None, None, 1_000).unwrap();
        assert_eq!((bare.gpu_own, bare.flip), (0, 500));
        assert!(Breakdown::new(2_000, None, None, None, 1_000).is_none());
    }
}
