use super::{Commits, Frame, end};

pub(super) struct FrameTimes {
    pub(super) variable: bool,
    pub(super) planned: Option<u64>,
    pub(super) deadline: Option<u64>,
    pub(super) target: Option<u64>,
    pub(super) wake: Option<u64>,
    pub(super) compose_end: Option<u64>,
    pub(super) gpu_done: Option<u64>,
    pub(super) gpu_done_source: Option<&'static str>,
    pub(super) gpu_uncertainty: u64,
    pub(super) wake_delay: u64,
    pub(super) scheduling: u64,
}

impl FrameTimes {
    pub(super) fn new(frame: &Frame<'_>, refresh: u64) -> Self {
        let variable = frame.repaint.is_some_and(|repaint| repaint.args[2] != 0);
        let planned = frame
            .wake
            .map(|event| event.args[2])
            .or_else(|| frame.repaint.map(|event| event.args[1]))
            .filter(|&time| time != 0 && !variable);
        let lead = (refresh / 2).min(4_000_000);
        let deadline = frame
            .wake
            .or(frame.armed)
            .map(|event| event.args[1])
            .or_else(|| planned.map(|time| time.saturating_sub(lead)));
        // The plan's vblank is the achievable target. Resetting it to the first vblank after an
        // input would blame frames for a vblank that was already impossible.
        let target = planned;
        let wake = frame.wake.or(frame.repaint).map(|event| event.timestamp_ns);
        let compose_end = frame.compose.map(end);

        // One source per frame: the loop-observed fence signal wins, never mixed with others.
        let (gpu_done, gpu_done_source, gpu_uncertainty) = if let Some(time) = frame.test_gpu_done {
            (Some(time), Some("test-timer"), 0)
        } else if let Some(time) = frame.fence_signalled {
            (Some(time), Some("fence-signalled"), 0)
        } else if let Some(event) = frame.gpu_done {
            let source = if event.args[3] == 1 {
                "calibrated-timestamp"
            } else {
                "estimated-timestamp"
            };
            (Some(event.args[1]), Some(source), event.args[2])
        } else {
            (frame.gpu_fence, frame.gpu_fence.map(|_| "fence-wake"), 0)
        };
        let wake_delay = frame.armed.zip(frame.wake).map_or(0, |(armed, wake)| {
            wake.args[3]
                .saturating_sub(armed.args[2])
                .min(wake.timestamp_ns.saturating_sub(wake.args[1]))
        });
        let scheduling = frame
            .compose
            .map_or(0, |event| event.args[1])
            .saturating_add(wake_delay);

        Self {
            variable,
            planned,
            deadline,
            target,
            wake,
            compose_end,
            gpu_done,
            gpu_done_source,
            gpu_uncertainty,
            wake_delay,
            scheduling,
        }
    }

    pub(super) fn causes(
        &self,
        frame: &Frame<'_>,
        commits: &Commits,
        rejected: bool,
        slow_compose: bool,
    ) -> Vec<&'static str> {
        classify(CauseEvidence {
            planned: self.planned,
            deadline: self.deadline,
            target: self.target,
            wake: self.wake,
            compose_end: self.compose_end,
            gpu_earliest: self
                .gpu_done
                .map(|done| done.saturating_sub(self.gpu_uncertainty)),
            atomic_end: frame.commits.iter().map(|event| end(event)).max(),
            wake_delay: self.wake_delay,
            scheduling: self.scheduling,
            slow_compose,
            rejected: rejected || frame.commits.iter().any(|event| event.args[1] != 0),
            idle: frame.repaint.is_some_and(|event| event.args[3] == 0)
                && commits.last_received.is_none(),
            last_received: commits.last_received,
            buffer_ready: commits.buffer_ready,
            input_dispatch_delay: commits.input_dispatch_delay,
        })
    }
}

struct CauseEvidence {
    planned: Option<u64>,
    deadline: Option<u64>,
    target: Option<u64>,
    wake: Option<u64>,
    compose_end: Option<u64>,
    gpu_earliest: Option<u64>,
    atomic_end: Option<u64>,
    wake_delay: u64,
    scheduling: u64,
    slow_compose: bool,
    rejected: bool,
    idle: bool,
    last_received: Option<u64>,
    buffer_ready: Option<u64>,
    input_dispatch_delay: Option<u64>,
}

fn classify(evidence: CauseEvidence) -> Vec<&'static str> {
    let after = |boundary: Option<u64>, time| {
        boundary
            .zip(time)
            .is_some_and(|(boundary, time)| time > boundary)
    };

    let after_vblank = |time| after(evidence.planned, time);
    let overrun = evidence
        .planned
        .zip(evidence.compose_end)
        .map_or(0, |(target, end)| end.saturating_sub(target));
    let late_wake = after_vblank(evidence.wake)
        || (overrun > 0
            && evidence
                .deadline
                .zip(evidence.wake)
                .is_some_and(|(deadline, wake)| wake.saturating_sub(deadline) >= overrun));
    let late_compose = after_vblank(evidence.compose_end);
    // A fence that signals at the vblank cannot make it: the flip needs it done before.
    let late_gpu = evidence
        .planned
        .zip(evidence.gpu_earliest)
        .is_some_and(|(planned, fence)| fence >= planned);
    let gpu_overrun = evidence
        .planned
        .zip(evidence.gpu_earliest)
        .map_or(0, |(target, end)| end.saturating_sub(target));
    // A late wake can leave too little time for GPU work even when CPU compose fits.
    let scheduling_miss = (overrun > 0 && evidence.scheduling >= overrun)
        || (gpu_overrun > 0 && evidence.wake_delay >= gpu_overrun)
        || (late_wake
            && evidence
                .planned
                .zip(evidence.wake)
                .is_some_and(|(target, wake)| {
                    wake > target && evidence.wake_delay >= wake - target
                }));
    let mut causes: Vec<_> = [
        ("input-dispatch", evidence.input_dispatch_delay.is_some()),
        ("kms-commit", evidence.rejected),
        ("scheduling", scheduling_miss),
        (
            "client-late",
            after(evidence.target, evidence.last_received),
        ),
        (
            "buffer-not-ready",
            after(evidence.deadline, evidence.buffer_ready)
                || after(evidence.target, evidence.buffer_ready),
        ),
        ("deadline-plan", late_wake),
        (
            "wm-cpu",
            evidence.slow_compose || (late_compose && !late_wake),
        ),
        ("gpu", late_gpu),
        (
            "kms-commit",
            !evidence.rejected && after_vblank(evidence.atomic_end) && !late_compose && !late_gpu,
        ),
        ("idle", evidence.idle),
    ]
    .into_iter()
    .filter_map(|(cause, applies)| applies.then_some(cause))
    .collect();

    // Missing timing evidence cannot distinguish driver scheduling from an unobserved fence.
    // Name the evidence that is missing; consumers match the `unobserved` prefix.
    if causes.is_empty() {
        causes.push(if evidence.planned.is_none() {
            "unobserved-no-vblank-plan"
        } else if evidence.compose_end.is_none() {
            "unobserved-no-compose"
        } else if evidence.gpu_earliest.is_none() {
            "unobserved-no-gpu-time"
        } else {
            "unobserved-nothing-late"
        });
    }

    causes
}

#[cfg(test)]
mod tests {
    use super::*;
    use stilra_trace::profile::Sample;

    fn sample(name: &'static str, timestamp_ns: u64, args: [u64; 4]) -> Sample {
        Sample {
            name,
            timestamp_ns,
            args,
            duration_ns: None,
            thread: 0,
            counter: false,
        }
    }

    fn late(planned: u64, gpu: Option<u64>) -> CauseEvidence {
        CauseEvidence {
            planned: Some(planned),
            deadline: None,
            target: Some(planned),
            wake: None,
            compose_end: Some(planned - 1),
            gpu_earliest: gpu,
            atomic_end: None,
            wake_delay: 0,
            scheduling: 0,
            slow_compose: false,
            rejected: false,
            idle: false,
            last_received: None,
            buffer_ready: None,
            input_dispatch_delay: None,
        }
    }

    #[test]
    fn a_fence_at_or_after_the_vblank_is_a_gpu_miss() {
        assert_eq!(classify(late(1_000, Some(1_000))), ["gpu"]);
        assert_eq!(classify(late(1_000, Some(1_500))), ["gpu"]);
        assert_eq!(
            classify(late(1_000, Some(999))),
            ["unobserved-nothing-late"]
        );
        assert_eq!(classify(late(1_000, None)), ["unobserved-no-gpu-time"]);
    }

    #[test]
    fn the_target_stays_the_planned_vblank_after_input() {
        let repaint = sample("frame-repaint", 10, [1, 100_000_000, 0, 1]);
        let frame = Frame {
            repaint: Some(&repaint),
            ..Frame::default()
        };
        let times = FrameTimes::new(&frame, 16_000_000);
        assert_eq!(times.target, Some(100_000_000));
        assert_eq!(times.target, times.planned);
    }
}
