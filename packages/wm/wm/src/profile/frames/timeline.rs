mod evidence;
mod flags;
mod presentation;

use super::{optional, surfaces::Commits};
use evidence::FrameTimes;
use flags::{Verdict, write_atomic};
use std::{
    collections::HashMap,
    io::{self, Write},
};

use stilra_trace::profile::{Sample, Snapshot};

#[derive(Default)]
struct Frame<'a> {
    repaint: Option<&'a Sample>,
    armed: Option<&'a Sample>,
    wake: Option<&'a Sample>,
    compose: Option<&'a Sample>,
    gpu_submit: Option<&'a Sample>,
    fence_start: Option<u64>,
    gpu_done: Option<&'a Sample>,
    gpu_fence: Option<u64>,
    fence_signalled: Option<u64>,
    cursor_only: bool,
    demand: Option<&'a Sample>,
    test_gpu_done: Option<u64>,
    planes: Option<&'a Sample>,
    direct: Option<u64>,
    commits: Vec<&'a Sample>,
    present_mode: Option<&'a Sample>,
    refused_planes: Vec<&'a Sample>,
    fake_kms: bool,
    headless_composited: Option<u64>,
    submit_id: Option<u64>,
}

pub(super) struct Timeline<'a> {
    frames: HashMap<u64, Frame<'a>>,
}

impl<'a> Timeline<'a> {
    pub(super) fn new(snapshot: &'a Snapshot) -> Self {
        let mut frames = HashMap::<_, Frame<'_>>::new();
        let mut composing = HashMap::new();
        // `frame-demand` carries the repaint deadline, not a sequence; join via the armed deadline.
        let mut demands = HashMap::new();

        for sample in snapshot.samples() {
            let [mut seq, mut value, _, _] = sample.args;

            if sample.name == "frame-demand" {
                demands.insert(sample.args[0], sample);
                continue;
            }

            if sample.name == "gpu-job-submit" {
                std::mem::swap(&mut seq, &mut value);
            }

            if sample.name == "frame-compose" {
                composing.insert(sample.thread, sample);
            } else if seq == 0
                && matches!(sample.name, "submit" | "fence")
                && let Some(compose) = composing.get(&sample.thread)
                && sample.timestamp_ns <= end(compose)
            {
                seq = compose.args[0];
            }

            if !matches!(
                sample.name,
                "frame-repaint"
                    | "frame-repaint-armed"
                    | "frame-repaint-wake"
                    | "frame-compose"
                    | "submit"
                    | "gpu-done"
                    | "frame-gpu-fence"
                    | "frame-fence-signalled"
                    | "frame-cursor-only"
                    | "frame-test-gpu-done"
                    | "fence"
                    | "frame-planes"
                    | "frame-direct"
                    | "frame-atomic"
                    | "kms-present-mode"
                    | "kms-test-refused-plane"
                    | "fake-kms-frame"
                    | "headless-composited"
                    | "gpu-job-submit"
            ) || seq == 0
            {
                continue;
            }

            let frame = frames.entry(seq).or_default();

            match sample.name {
                "frame-repaint" => frame.repaint = Some(sample),
                "frame-repaint-armed" => frame.armed = Some(sample),
                "frame-repaint-wake" => frame.wake = Some(sample),
                "frame-compose" => frame.compose = Some(sample),
                "submit" => frame.gpu_submit = Some(sample),
                "gpu-done" => frame.gpu_done = Some(sample),
                "frame-gpu-fence" => frame.gpu_fence = Some(sample.timestamp_ns),
                "frame-fence-signalled" => frame.fence_signalled = Some(value),
                "frame-cursor-only" => frame.cursor_only = true,
                "frame-test-gpu-done" => frame.test_gpu_done = Some(sample.timestamp_ns),
                "fence" => {
                    frame.fence_start = Some(sample.timestamp_ns);
                    frame.gpu_fence = Some(end(sample));
                }
                "frame-planes" => frame.planes = Some(sample),
                "frame-direct" => frame.direct = Some(value),
                "frame-atomic" => frame.commits.push(sample),
                "kms-present-mode" => frame.present_mode = Some(sample),
                "kms-test-refused-plane" => frame.refused_planes.push(sample),
                "fake-kms-frame" => frame.fake_kms = true,
                "headless-composited" => frame.headless_composited = Some(sample.timestamp_ns),
                "gpu-job-submit" => frame.submit_id = Some(value),
                _ => {}
            }
        }

        for frame in frames.values_mut() {
            frame.demand = frame
                .armed
                .or(frame.wake)
                .and_then(|event| demands.get(&event.args[1]))
                .copied();
        }

        Self { frames }
    }

    pub(super) fn write(
        &self,
        out: &mut impl Write,
        sample: &Sample,
        flip: Option<&Sample>,
        compose_ns: Option<u64>,
        commits: &Commits,
    ) -> io::Result<()> {
        let empty = Frame::default();
        let frame = self.frames.get(&sample.args[0]).unwrap_or(&empty);
        let refresh = sample.args[2];
        let times = FrameTimes::new(frame, refresh, commits.input);
        let derived = Derived::new(frame, &times, sample, flip, compose_ns, commits);
        frame.write_times(out, &times, &derived, flip, commits)?;
        write!(
            out,
            r#","repaint_timer_basis":"{}""#,
            frame.timer_basis(&times)
        )?;
        let verdict = Verdict {
            variable: times.variable,
            missed: derived.missed,
            stale: derived.stale,
        };
        frame.write_flags(out, verdict, &derived.causes, times.gpu_done_source)?;
        frame.write_present_mode(out, flip)?;
        write_atomic(out, &frame.commits)
    }
}

/// Values derived from the raw samples; no kernel tracepoints exist for them.
struct Derived {
    /// Slack the GPU left before the flip.
    gpu_slack: Option<u64>,
    /// How long the flip took after the final real atomic commit returned.
    commit_to_flip: Option<u64>,
    commit_age: Option<u64>,
    input_to_photon: Option<u64>,
    missed: bool,
    stale: bool,
    causes: Vec<&'static str>,
}

impl Derived {
    fn new(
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
    fn write_times(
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

    fn timer_basis(&self, times: &FrameTimes) -> &'static str {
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

fn end(event: &Sample) -> u64 {
    event
        .timestamp_ns
        .saturating_add(event.duration_ns.unwrap_or(0))
}
