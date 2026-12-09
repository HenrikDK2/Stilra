mod surfaces;
mod timeline;

use std::{
    collections::{BTreeMap, HashMap},
    io::{self, Write},
};

use stilra_trace::profile::{Sample, Snapshot, json_string};
use surfaces::Surfaces;
use timeline::Timeline;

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

pub(super) fn write(
    out: &mut impl Write,
    snapshot: &Snapshot,
    outputs: &[(u64, String)],
    app_ids: &BTreeMap<u64, String>,
) -> io::Result<()> {
    let mut gpu = HashMap::<_, u64>::new();

    for sample in snapshot.samples().iter().filter(|sample| {
        sample.name.starts_with("gpu-")
            && !sample.name.starts_with("gpu-job-")
            && !sample.name.starts_with("gpu-pipeline-")
            && sample.name != "gpu-done"
            && sample.args[1] != 0
    }) {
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
    let mut rows = Rows {
        outputs,
        surfaces: Surfaces::new(snapshot, app_ids),
        timeline: Timeline::new(snapshot),
    };

    for sample in snapshot.samples() {
        if matches!(sample.name, "output-frame" | "frame-rejected") {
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

            rows.write(out, sample, flip, stages)?;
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

/// Output ids and names, copied on the loop thread so the render needs no `State`.
pub(super) fn output_names(state: &crate::State) -> Vec<(u64, String)> {
    state
        .outputs
        .iter()
        .map(|head| (u64::from(head.id), head.name.clone()))
        .collect()
}

struct Rows<'a> {
    outputs: &'a [(u64, String)],
    surfaces: Surfaces<'a>,
    timeline: Timeline<'a>,
}

impl Rows<'_> {
    fn write(
        &mut self,
        out: &mut impl Write,
        sample: &Sample,
        flip: Option<&Sample>,
        mut stages: Stages,
    ) -> io::Result<()> {
        let [frame, output, refresh_ns, _] = sample.args;
        write!(out, r#"{{"frame":{frame},"output":"#)?;

        if let Some((_, name)) = self.outputs.iter().find(|(id, _)| *id == output) {
            json_string(out, name)?;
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

        let commits = self
            .surfaces
            .write(out, frame, output, flip.map(|event| event.args[1]))?;

        if let Some(ready) = commits.longest_ready {
            stages.add("commit_ready", ready);
        }

        self.timeline
            .write(out, sample, flip, stages.get("compose"), &commits)?;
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
}

fn optional(out: &mut impl Write, value: Option<u64>) -> io::Result<()> {
    match value {
        Some(value) => write!(out, "{value}"),
        None => out.write_all(b"null"),
    }
}
