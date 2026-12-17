mod breakdown;
mod derived;
mod evidence;
mod flags;
mod presentation;

use super::{gauges::Pacing, optional, surfaces::Commits};
use derived::Derived;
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
    client_wait: Option<u64>,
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
                    | "frame-client-wait"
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
                "frame-client-wait" => frame.client_wait = Some(value),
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

    /// Compose start, render-submit end (the headless composite stands in) and whether the
    /// frame came from the headless or fake-KMS path, for the input trace.
    pub(super) fn render(&self, frame: u64) -> (Option<u64>, Option<u64>, bool) {
        let Some(frame) = self.frames.get(&frame) else {
            return (None, None, false);
        };
        (
            frame.compose.map(|event| event.timestamp_ns),
            frame.gpu_submit.map(end).or(frame.headless_composited),
            frame.headless_composited.is_some() || frame.fake_kms,
        )
    }

    pub(super) fn write(
        &self,
        out: &mut impl Write,
        sample: &Sample,
        flip: Option<&Sample>,
        compose_ns: Option<u64>,
        commits: &Commits,
    ) -> io::Result<Pacing> {
        let empty = Frame::default();
        let frame = self.frames.get(&sample.args[0]).unwrap_or(&empty);
        let refresh = sample.args[2];
        let times = FrameTimes::new(frame, refresh);
        let derived = Derived::new(frame, &times, sample, flip, compose_ns, commits);
        frame.write_times(out, &times, &derived, flip, commits)?;
        frame.write_breakdown(out, &times, flip.map(|event| event.args[1]))?;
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
        write_atomic(out, &frame.commits)?;

        // A repaint without damage or a received commit presented nothing new.
        let repainted = frame
            .repaint
            .filter(|event| event.args[3] != 0)
            .map(|event| event.timestamp_ns);
        let idle = frame.repaint.is_some_and(|event| event.args[3] == 0)
            && commits.oldest_received.is_none();
        Ok(Pacing {
            target: times.target,
            pending_since: commits.oldest_received.or(repainted),
            content: !idle,
        })
    }
}

fn end(event: &Sample) -> u64 {
    event
        .timestamp_ns
        .saturating_add(event.duration_ns.unwrap_or(0))
}
