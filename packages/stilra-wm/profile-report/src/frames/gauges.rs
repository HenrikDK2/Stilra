//! Owner gauges for `profiler.json`: input-to-photon per device type, frame pacing, time to
//! interactive and session transitions. Built from the same samples as `frames.jsonl`.
mod sim;
mod spans;
#[cfg(test)]
mod tests;
mod trace;

pub(super) use trace::Observation;
pub use trace::STAGES as INPUT_STAGES;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::{self, Write},
};

use stilra_trace::profile::Sample;

pub use spans::{
    INTERACTIVE, KINDS, LAUNCHER, MODE_CHANGE, OUTPUT_HOTPLUG, RESUME, TRANSITIONS, VT_SWITCH,
    WORKSPACE_SWITCH,
};

/// Records the request that starts a span, for `Gauges` to pair with a presented frame.
#[inline]
pub fn request(kind: u64) {
    stilra_trace::profile::instant!("ux-request", [kind, 0, 0, 0]);
}

/// An input without a dispatch link answers at the next flip only within this window.
const OTHER_WINDOW_NS: u64 = 250_000_000;

/// The device type an input latency belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Device {
    Keyboard,
    Mouse,
    Other,
}

impl Device {
    const ALL: [Self; 3] = [Self::Keyboard, Self::Mouse, Self::Other];

    pub fn name(self) -> &'static str {
        match self {
            Self::Keyboard => "keyboard",
            Self::Mouse => "mouse",
            Self::Other => "other",
        }
    }
}

/// Nearest-rank percentile of sorted values.
pub fn percentile(sorted: &[u64], fraction: f64) -> Option<u64> {
    let last = sorted.len().checked_sub(1)?;
    let rank = (fraction * sorted.len() as f64).ceil() as usize;
    Some(sorted[rank.saturating_sub(1).min(last)])
}

#[derive(Default)]
pub struct Gauges {
    input: [Vec<u64>; 3],
    counted: HashSet<u64>,
    intervals: Vec<u64>,
    missed: u64,
    judder: u64,
    outputs: HashMap<u64, Last>,
    spans: BTreeMap<&'static str, Vec<u64>>,
    trace: trace::Trace,
    sim: sim::Sim,
}

/// An output's previous present, for the next interval.
struct Last {
    presented: u64,
    interval: Option<u64>,
    sequence: u64,
}

/// What a presented frame had pending, so idle gaps are not pacing failures.
#[derive(Clone, Copy, Default)]
pub(super) struct Pacing {
    /// The vblank the plan could achieve for the frame.
    pub(super) target: Option<u64>,
    /// When its content became pending; `None` when unknown.
    pub(super) pending_since: Option<u64>,
    /// False for a frame with nothing pending (a demand-driven idle repaint).
    pub(super) content: bool,
}

impl Pacing {
    /// A frame whose content was pending since `pending_since`.
    #[cfg(test)]
    pub(super) fn pending(target: Option<u64>, pending_since: Option<u64>) -> Self {
        Self {
            target,
            pending_since,
            content: true,
        }
    }
}

impl Gauges {
    /// One presented frame of `output`: its interval, missed vblanks and judder. The interval
    /// and judder run only between frames whose content waited across the previous present;
    /// a frame that became pending after it follows an idle gap, which is not a skip. A frame
    /// is missed only when it had content and presented after its target vblank.
    pub(super) fn present(
        &mut self,
        output: u64,
        refresh: u64,
        presented: u64,
        sequence: u64,
        pacing: Pacing,
    ) {
        let last = self.outputs.insert(
            output,
            Last {
                presented,
                interval: None,
                sequence,
            },
        );

        // Same tolerance as the frame's `missed` flag: DRM timestamps truncate to microseconds.
        if pacing.content
            && refresh != 0
            && let Some(target) = pacing.target
            && presented > target.saturating_add(refresh / 2)
        {
            self.missed += (presented - target + refresh / 2) / refresh;
        }

        let Some(last) = last else { return };
        let idle_gap =
            !pacing.content || pacing.pending_since.is_some_and(|at| at > last.presented);

        if idle_gap {
            return;
        }

        let Some(interval) = presented.checked_sub(last.presented) else {
            return;
        };

        self.intervals.push(interval);

        if pacing.target.is_none() || refresh == 0 {
            self.missed += sequence.saturating_sub(last.sequence).saturating_sub(1);
        }

        // A change of more than one refresh period between successive intervals is a judder.
        if refresh != 0
            && last
                .interval
                .is_some_and(|before| interval.abs_diff(before) > refresh)
        {
            self.judder += 1;
        }

        if let Some(now) = self.outputs.get_mut(&output) {
            now.interval = Some(interval);
        }
    }

    /// The first frame that answers a dispatched input; later frames of the same input are not counted.
    pub(super) fn input(&mut self, device: Device, dispatch: u64, latency_ns: u64) {
        if self.counted.insert(dispatch) {
            self.input[device as usize].push(latency_ns);
        }
    }

    /// Traces one answered input through the compositor's stages.
    pub(super) fn trace(&mut self, one: &Observation) {
        self.trace.observe(one);
    }

    /// Adds what needs no frame row: unlinked device types and the spans.
    pub(super) fn finish(&mut self, samples: &[Sample], app_ids: &BTreeMap<u64, String>) {
        let mut presents: Vec<u64> = samples
            .iter()
            .filter(|sample| sample.name == "page-flip")
            .map(|sample| sample.args[1])
            .collect();
        presents.sort_unstable();

        // EV_SYN, EV_KEY, EV_REL and EV_MSC reach the dispatch link; the rest answer at the next flip.
        for sample in samples.iter().filter(|s| s.name == "evdev-input") {
            let [stamp, kind, ..] = sample.args;
            let at = presents.partition_point(|&flip| flip < stamp);

            if stamp != 0
                && !matches!(kind, 0 | 1 | 2 | 4)
                && let Some(latency) = presents.get(at).map(|flip| flip - stamp)
                && latency <= OTHER_WINDOW_NS
            {
                self.input[Device::Other as usize].push(latency);
            }
        }

        self.spans = spans::resolve(samples, &presents, app_ids);
        self.sim = sim::Sim::resolve(samples);
    }

    pub fn input_latencies(&self, device: Device) -> &[u64] {
        &self.input[device as usize]
    }

    pub fn span(&self, name: &str) -> &[u64] {
        self.spans.get(name).map_or(&[], Vec::as_slice)
    }

    pub fn missed_vblanks(&self) -> u64 {
        self.missed
    }

    pub fn judder(&self) -> u64 {
        self.judder
    }

    /// Frames the simulated display's GPU model timed; zero on a real display.
    pub fn simulated_frames(&self) -> usize {
        self.sim.frames()
    }

    pub fn frame_time(&self, fraction: f64) -> Option<u64> {
        let mut sorted = self.intervals.clone();
        sorted.sort_unstable();
        percentile(&sorted, fraction)
    }

    /// `,"gauges":{...}`: a null is unknown, `n` counts the observations behind a row.
    pub fn write(&self, out: &mut impl Write) -> io::Result<()> {
        out.write_all(br#","gauges":{"input_to_photon":{"#)?;

        for (index, device) in Device::ALL.into_iter().enumerate() {
            comma(out, index)?;
            write!(out, "\"{}\":", device.name())?;
            stats(out, &self.input[device as usize])?;
        }

        let mut sorted = self.intervals.clone();
        sorted.sort_unstable();
        write!(
            out,
            r#"}},"frame_pacing":{{"frames":{},"missed_vblanks":{},"judder":{}"#,
            sorted.len(),
            self.missed,
            self.judder
        )?;
        for (key, fraction) in [("p50_ns", 0.5), ("p99_ns", 0.99), ("p999_ns", 0.999)] {
            write!(out, ",\"{key}\":")?;
            optional(out, percentile(&sorted, fraction))?;
        }
        self.sim.write(out)?;

        for (key, names) in [
            ("time_to_interactive", INTERACTIVE),
            ("session_transitions", TRANSITIONS),
        ] {
            write!(out, r#"}},"{key}":{{"#)?;

            for (index, name) in names.iter().enumerate() {
                comma(out, index)?;
                write!(out, "\"{name}\":")?;
                stats(out, self.span(name))?;
            }
        }

        out.write_all(b"}")?;
        self.trace.write(out)?;
        out.write_all(b"}")
    }
}

fn comma(out: &mut impl Write, index: usize) -> io::Result<()> {
    if index != 0 {
        out.write_all(b",")?;
    }
    Ok(())
}

fn optional(out: &mut impl Write, value: Option<u64>) -> io::Result<()> {
    match value {
        Some(value) => write!(out, "{value}"),
        None => out.write_all(b"null"),
    }
}

fn stats(out: &mut impl Write, values: &[u64]) -> io::Result<()> {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    write!(out, r#"{{"n":{}"#, sorted.len())?;

    for (key, fraction) in [("p50_ns", 0.5), ("p99_ns", 0.99), ("p999_ns", 0.999)] {
        write!(out, ",\"{key}\":")?;
        optional(out, percentile(&sorted, fraction))?;
    }

    out.write_all(b"}")
}
