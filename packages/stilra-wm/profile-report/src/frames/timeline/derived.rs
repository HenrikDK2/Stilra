//! Values derived from a frame's raw samples, and the fields written from them.
use super::{Commits, Frame, FrameTimes, end, optional};
use std::io::{self, Write};
use stilra_trace::profile::Sample;

/// Values derived from the raw samples; no kernel tracepoints exist for them.
pub(super) struct Derived {
    /// Slack the GPU left before the flip.
    gpu_slack: Option<u64>,
    /// How long the flip took after the final real atomic commit returned.
    commit_to_flip: Option<u64>,
    commit_age: Option<u64>,
    input_to_photon: Option<u64>,
    pub(super) missed: bool,
    pub(super) stale: bool,
    pub(super) causes: Vec<&'static str>,
}

impl Derived {
    pub(super) fn new(
        frame: &Frame<'_>,
        times: &FrameTimes,
        sample: &Sample,
        flip: Option<&Sample>,
        compose_ns: Option<u64>,
        commits: &Commits,
    ) -> Self {
        let refresh = sample.args[2];
        let presented = flip.map(|event| event.args[1]);
        let gpu_slack = presented
            .zip(times.gpu_done)
            .and_then(|(presented, done)| presented.checked_sub(done));
        let commit_to_flip = presented
            .zip(
                frame
                    .commits
                    .iter()
                    .filter(|attempt| attempt.args[2] == 0 && attempt.args[1] == 0)
                    .map(|attempt| end(attempt))
                    .max(),
            )
            .and_then(|(presented, returned)| presented.checked_sub(returned));
        let commit_age = presented
            .zip(commits.oldest_received)
            .and_then(|(presented, received)| presented.checked_sub(received));
        let input_to_photon = presented
            .zip(commits.input)
            .and_then(|(presented, input)| presented.checked_sub(input));
        let rejected = sample.name == "frame-rejected";
        let missed = times
            .target
            .zip(presented)
            .is_some_and(|(planned, actual)| {
                // DRM timestamps truncate to microseconds. Half a period also tolerates grid drift.
                actual > planned.saturating_add(refresh / 2)
            });
        let stale = refresh != 0 && commit_age.is_some_and(|age| age > refresh);
        let compose_duration = frame
            .compose
            .and_then(|event| event.duration_ns)
            .or(compose_ns);
        let slow_compose = refresh != 0 && compose_duration.is_some_and(|ns| ns > refresh);

        let failed_atomic = frame.commits.iter().any(|attempt| attempt.args[1] != 0);
        let causes = if missed
            || stale
            || rejected
            || slow_compose
            || failed_atomic
            || commits.input_dispatch_delay.is_some()
        {
            times.causes(frame, commits, rejected, slow_compose)
        } else {
            Vec::new()
        };

        Self {
            gpu_slack,
            commit_to_flip,
            commit_age,
            input_to_photon,
            missed,
            stale,
            causes,
        }
    }
}

impl Frame<'_> {
    pub(super) fn write_times(
        &self,
        out: &mut impl Write,
        times: &FrameTimes,
        derived: &Derived,
        flip: Option<&Sample>,
        commits: &Commits,
    ) -> io::Result<()> {
        let frame = self;
        let FrameTimes {
            planned,
            deadline,
            target,
            wake,
            compose_end,
            gpu_done,
            scheduling,
            ..
        } = *times;
        let Derived {
            gpu_slack,
            commit_to_flip,
            commit_age,
            input_to_photon,
            ..
        } = *derived;
        for (name, value) in [
            ("input_arrival_ns", commits.input),
            ("input_to_photon_ns", input_to_photon),
            (
                "input_dispatch_delay_ns",
                commits.input_dispatch_delay.or(commits.device_delay),
            ),
            ("device_to_dispatch_ns", commits.device_delay),
            (
                "repaint_armed_ns",
                frame.armed.map(|event| event.timestamp_ns),
            ),
            ("armed_deadline_ns", frame.armed.map(|event| event.args[1])),
            ("first_commit_applied_ns", commits.first_applied),
            ("last_commit_applied_ns", commits.last_applied),
            ("last_commit_received_ns", commits.last_received),
            ("buffer_ready_ns", commits.buffer_ready),
            ("repaint_wake_ns", wake),
            ("repaint_deadline_ns", deadline),
            ("planned_vblank_ns", planned),
            ("target_vblank_ns", target),
            (
                "compose_start_ns",
                frame.compose.map(|event| event.timestamp_ns),
            ),
            ("compose_end_ns", compose_end),
            (
                "gpu_submit_ns",
                frame.gpu_submit.map(end).or(frame.fence_start),
            ),
            ("gpu_done_ns", gpu_done),
            (
                "gpu_timing_uncertainty_ns",
                frame.gpu_done.map(|event| event.args[2]),
            ),
            ("page_flip_event_ns", flip.map(|event| event.timestamp_ns)),
            ("content_age_ns", commit_age),
            ("oldest_surface_id", commits.oldest_surface),
            ("scheduler_delay_ns", frame.compose.map(|_| scheduling)),
            (
                "wm_cpu",
                frame
                    .compose
                    .map(|event| event.args[2])
                    .filter(|&cpu| cpu != u64::MAX),
            ),
            (
                "wm_scheduler_policy",
                frame
                    .compose
                    .map(|event| event.args[3])
                    .filter(|&policy| policy != u64::MAX),
            ),
            ("direct_surface_id", frame.direct),
            ("composited_ns", frame.headless_composited),
            ("submit_id", frame.submit_id),
            ("gpu_slack_ns", gpu_slack),
            ("commit_to_flip_ns", commit_to_flip),
            ("repaint_lead_ns", frame.armed.map(|event| event.args[3])),
            ("demand_wake_ns", frame.demand.map(|event| event.args[1])),
            ("demand_compose_ns", frame.demand.map(|event| event.args[2])),
            ("demand_gpu_ns", frame.demand.map(|event| event.args[3])),
        ] {
            write!(out, ",\"{name}\":")?;
            optional(out, value)?;
        }

        Ok(())
    }

    pub(super) fn timer_basis(&self, times: &FrameTimes) -> &'static str {
        let frame = self;
        let (variable, deadline) = (times.variable, times.deadline);
        match (frame.armed, frame.wake) {
            (Some(_), Some(_)) => "armed-and-woke",
            (Some(_), None) => "wake-unobserved",
            (None, Some(_)) => "arm-unobserved",
            _ if frame.headless_composited.is_some() => "headless",
            _ if variable => "variable-refresh",
            _ if deadline.is_some() => "estimated-from-vblank",
            _ => "unobserved",
        }
    }
}
