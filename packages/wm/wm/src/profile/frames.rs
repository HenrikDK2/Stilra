use crate::State;
use std::{
    collections::{HashMap, HashSet},
    io::{self, Write},
};

use stilra_trace::profile::{Sample, Snapshot, json_string};

const STAGES: [&str; 18] = [
    "compose",
    "damage",
    "blur",
    "shadow",
    "scale",
    "icc",
    "upload",
    "record",
    "submit",
    "fence",
    "flip",
    "flip_event",
    "feedback",
    "frame_callbacks",
    "capture",
    "commit_ready",
    "timer_late",
    "gpu",
];

#[derive(Clone, Copy, Default)]
struct Stages([Option<u64>; STAGES.len()]);

impl Stages {
    fn add(&mut self, name: &str, duration: u64) {
        if let Some(index) = STAGES.iter().position(|stage| *stage == name) {
            let stage = &mut self.0[index];
            *stage = Some(stage.unwrap_or(0).saturating_add(duration));
        }
    }

    fn get(&self, name: &str) -> Option<u64> {
        STAGES
            .iter()
            .position(|stage| *stage == name)
            .and_then(|index| self.0[index])
    }

    fn miss_reason(&self, refresh_ns: u64) -> &'static str {
        for (stage, reason) in [
            ("compose", "\"compose_over_budget\""),
            ("timer_late", "\"repaint_timer_late\""),
            ("fence", "\"fence\""),
            ("flip", "\"scanout\""),
        ] {
            if self
                .get(stage)
                .is_some_and(|duration| duration > refresh_ns)
            {
                return reason;
            }
        }

        "null"
    }
}

pub(super) fn write(out: &mut impl Write, snapshot: &Snapshot, state: &State) -> io::Result<()> {
    let mut gpu = HashMap::<_, u64>::new();

    for sample in snapshot
        .samples()
        .iter()
        .filter(|sample| sample.name.starts_with("gpu-") && sample.args[1] != 0)
    {
        let total = gpu.entry(sample.args[0]).or_default();
        *total = total.saturating_add(sample.args[1]);
    }

    let flips: HashMap<_, _> = snapshot
        .samples()
        .iter()
        .filter(|sample| matches!(sample.name, "page-flip" | "nested-presented"))
        .map(|sample| (sample.args[0], sample))
        .collect();
    let feedback: HashMap<_, _> = snapshot
        .samples()
        .iter()
        .filter(|sample| sample.name == "presentation-feedback")
        .map(|sample| (sample.args[0], sample.duration_ns))
        .collect();
    let mut pending = Stages::default();
    let mut compose_stall = None;
    let mut previous = None;
    let mut current = Stages::default();
    let mut surfaces = Surfaces::new(snapshot);

    for sample in snapshot.samples() {
        if sample.name == "output-frame" {
            let sequence = sample.args[0];

            if previous != Some(sequence) {
                current = std::mem::take(&mut pending);

                if let Some(stall) = compose_stall.take() {
                    current.add("compose", stall);
                }

                previous = Some(sequence);
            }

            let flip = flips.get(&sequence).copied();
            let mut stages = current;

            if let Some(duration) = gpu.get(&sequence) {
                stages.add("gpu", *duration);
            }

            if let Some(flip) = flip {
                stages.add("flip", flip.args[1].saturating_sub(sample.timestamp_ns));

                if let Some(delivery) = flip.timestamp_ns.checked_sub(flip.args[1]) {
                    stages.add("flip_event", delivery);
                }
            }

            if let Some(Some(duration)) = feedback.get(&sequence) {
                stages.add("feedback", *duration);
            }

            row(out, sample, flip, stages, state, &mut surfaces)?;
        } else if sample.name == "compose-test-stall" {
            compose_stall = sample.duration_ns;
        } else if sample.name == "compose" {
            // A new draw supersedes work that never produced a frame marker.
            if pending.get("compose").is_some() {
                pending = Stages::default();
            }

            pending.add("compose", sample.duration_ns.unwrap_or(0));
        } else if sample.name == "kms-repaint-deadline" {
            pending.add(
                "timer_late",
                sample.timestamp_ns.saturating_sub(sample.args[0]),
            );
        } else if let Some(duration) = sample.duration_ns {
            pending.add(sample.name, duration);
        }
    }

    Ok(())
}

fn row(
    out: &mut impl Write,
    sample: &Sample,
    flip: Option<&Sample>,
    mut stages: Stages,
    state: &State,
    surfaces: &mut Surfaces<'_>,
) -> io::Result<()> {
    let [frame, output, refresh_ns, _] = sample.args;
    write!(out, r#"{{"frame":{frame},"output":"#)?;

    if let Some(head) = state
        .outputs
        .iter()
        .find(|head| u64::from(head.id) == output)
    {
        json_string(out, &head.name)?;
    } else {
        write!(out, "\"output-{output}\"")?;
    }

    write!(
        out,
        r#","frame_ns":{},"refresh_ns":{refresh_ns},"presented_ns":"#,
        sample.timestamp_ns
    )?;
    optional(out, flip.map(|event| event.args[1]))?;
    out.write_all(br#","vblank_sequence":"#)?;
    optional(out, flip.map(|event| event.args[2]))?;
    out.write_all(br#","duration_ns":"#)?;
    optional(out, stages.get("compose"))?;

    if let Some(ready) = surfaces.write(out, frame, output, flip.map(|event| event.args[1]))? {
        stages.add("commit_ready", ready);
    }

    out.write_all(br#","stages_ns":{"#)?;

    for (index, (name, value)) in STAGES.iter().zip(stages.0).enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }

        write!(out, "\"{name}\":")?;
        optional(out, value)?;
    }

    writeln!(
        out,
        r#"}},"miss_reason":{}}}"#,
        stages.miss_reason(refresh_ns)
    )
}

struct Surfaces<'a> {
    frames: HashMap<(u64, u64), Vec<&'a Sample>>,
    commits: HashMap<(u64, u64), (u64, u64)>,
    rendered: HashSet<(u64, u64, u64)>,
    presented: HashSet<(u64, u64, u64)>,
}

impl<'a> Surfaces<'a> {
    fn new(snapshot: &'a Snapshot) -> Self {
        let mut frames = HashMap::<_, Vec<_>>::new();
        let mut commits = HashSet::new();
        let mut applied = HashMap::new();

        for sample in snapshot.samples() {
            match sample.name {
                "frame-surface" => frames
                    .entry((sample.args[0], sample.args[1]))
                    .or_default()
                    .push(sample),
                "client-commit" => {
                    commits.insert((sample.args[0], sample.timestamp_ns));
                }
                "surface-applied" => {
                    let [id, generation, receipt, _] = sample.args;

                    if commits.contains(&(id, receipt)) {
                        applied.insert((id, generation), (receipt, sample.timestamp_ns));
                    }
                }
                _ => {}
            }
        }

        Self {
            frames,
            commits: applied,
            rendered: HashSet::new(),
            presented: HashSet::new(),
        }
    }

    fn write(
        &mut self,
        out: &mut impl Write,
        frame: u64,
        output: u64,
        presented_ns: Option<u64>,
    ) -> io::Result<Option<u64>> {
        out.write_all(br#","input_to_photon_ns":null,"surfaces":["#)?;
        let mut longest = None;
        let mut longest_ready = None;

        for (index, surface) in self
            .frames
            .get(&(frame, output))
            .into_iter()
            .flatten()
            .enumerate()
        {
            let [_, _, id, generation] = surface.args;

            if index != 0 {
                out.write_all(b",")?;
            }

            write!(
                out,
                r#"{{"surface_id":{id},"commit_sequence":{generation},"app_id":"#
            )?;

            super::APP_IDS.with_borrow(|ids| match ids.get(&id) {
                Some(app_id) => json_string(out, app_id),
                None => out.write_all(b"null"),
            })?;

            let commit = self.commits.get(&(id, generation));
            out.write_all(br#","commit_received_ns":"#)?;
            optional(out, commit.map(|&(received, _)| received))?;
            out.write_all(br#","commit_applied_ns":"#)?;
            optional(out, commit.map(|&(_, applied)| applied))?;
            let timing = presented_ns
                .filter(|_| self.presented.insert((id, generation, output)))
                .zip(commit);
            let latency =
                timing.and_then(|(presented, &(received, _))| presented.checked_sub(received));
            let ready = commit
                .filter(|_| self.rendered.insert((id, generation, output)))
                .and_then(|&(received, applied)| applied.checked_sub(received));
            longest = longest.max(latency);
            longest_ready = longest_ready.max(ready);
            out.write_all(br#","commit_to_photon_ns":"#)?;
            optional(out, latency)?;
            out.write_all(b"}")?;
        }

        out.write_all(br#"],"commit_to_photon_ns":"#)?;
        optional(out, longest)?;
        Ok(longest_ready)
    }
}

fn optional(out: &mut impl Write, value: Option<u64>) -> io::Result<()> {
    match value {
        Some(value) => write!(out, "{value}"),
        None => out.write_all(b"null"),
    }
}
