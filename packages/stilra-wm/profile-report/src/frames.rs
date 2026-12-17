mod stages;
mod surfaces;
mod timeline;

use std::{
    collections::{BTreeMap, HashMap},
    io::{self, Write},
};

use stilra_trace::profile::{Sample, Snapshot, json_string};
use surfaces::Surfaces;
use timeline::Timeline;

pub use stages::{STAGES, Stages, is_stage_sample};

pub fn write(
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

    let mut builder = StageBuilder::new(snapshot.samples());
    let mut rows = Rows {
        outputs,
        surfaces: Surfaces::new(snapshot, app_ids),
        timeline: Timeline::new(snapshot),
    };

    for sample in snapshot.samples() {
        if let Some((flip, stages)) = builder.frame(sample, &gpu) {
            rows.write(out, sample, flip, stages)?;
        } else {
            builder.observe(sample);
        }
    }

    Ok(())
}

/// Assembles each frame record's stages from the samples around its frame marker.
struct StageBuilder<'a> {
    flips: HashMap<u64, &'a Sample>,
    feedback: HashMap<u64, Option<u64>>,
    /// Summed `kms-frame-callbacks` time per frame sequence (flip-time or early sends).
    callbacks: HashMap<u64, u64>,
    pending: Stages,
    compose_stall: Option<u64>,
    previous: Option<u64>,
    current: Stages,
    record: Option<(u64, u64)>,
    submit: Option<(u64, u64)>,
}

impl<'a> StageBuilder<'a> {
    fn new(samples: &'a [Sample]) -> Self {
        let mut callbacks = HashMap::<u64, u64>::new();

        for sample in samples.iter().filter(|s| s.name == "kms-frame-callbacks") {
            let total = callbacks.entry(sample.args[0]).or_default();
            *total = total.saturating_add(sample.duration_ns.unwrap_or(0));
        }

        Self {
            flips: samples
                .iter()
                .filter(|sample| sample.name == "page-flip")
                .map(|sample| (sample.args[0], sample))
                .collect(),
            feedback: samples
                .iter()
                .filter(|sample| sample.name == "presentation-feedback")
                .map(|sample| (sample.args[0], sample.duration_ns))
                .collect(),
            callbacks,
            pending: Stages::default(),
            compose_stall: None,
            previous: None,
            current: Stages::default(),
            record: None,
            submit: None,
        }
    }

    /// The flip and stages of a frame marker sample; `None` for any other sample.
    fn frame(
        &mut self,
        sample: &Sample,
        gpu: &HashMap<u64, u64>,
    ) -> Option<(Option<&'a Sample>, Stages)> {
        if !matches!(sample.name, "output-frame" | "frame-rejected") {
            return None;
        }

        let sequence = sample.args[0];

        if self.previous != Some(sequence) {
            self.current = std::mem::take(&mut self.pending);

            if let Some(stall) = self.compose_stall.take() {
                self.current.add("compose", stall);
            }

            self.previous = Some(sequence);
        }

        let flip = self.flips.get(&sequence).copied();
        let mut stages = self.current;

        if let Some(duration) = gpu.get(&sequence) {
            stages.add("gpu", *duration);
        }

        if let Some(flip) = flip {
            stages.add("flip", flip.args[1].saturating_sub(sample.timestamp_ns));
            // The event is read after the kernel stamps it. A stamp that is not behind the
            // read (coarse or predicted vblank time) is a zero delivery, not a missing stage.
            stages.add("flip_event", flip.timestamp_ns.saturating_sub(flip.args[1]));
        }

        if let Some(Some(duration)) = self.feedback.get(&sequence) {
            stages.add("feedback", *duration);
        }

        if let Some(duration) = self.callbacks.get(&sequence) {
            stages.add("frame_callbacks", *duration);
        }

        Some((flip, stages))
    }

    fn observe(&mut self, sample: &Sample) {
        if sample.name == "compose-test-stall" {
            self.compose_stall = sample.duration_ns;
        } else if sample.name == "compose" {
            // A new draw supersedes work that never produced a frame marker.
            if self.pending.get("compose").is_some() {
                self.pending = Stages::default();
            }

            self.pending.add("compose", sample.duration_ns.unwrap_or(0));
        } else if sample.name == "kms-repaint-deadline" {
            self.pending.add(
                "timer_late",
                sample.timestamp_ns.saturating_sub(sample.args[0]),
            );
        } else if let Some(duration) = sample.duration_ns {
            let name = if sample.name == "capture-readback" {
                "capture"
            } else {
                sample.name
            };
            self.pending.add(name, duration);
            self.nest(sample, name, duration);
        }
    }

    /// `record` runs inside `submit` on the tuned-output path, so the same time would count
    /// twice. Takes the record time off submit, whichever sample arrives first.
    fn nest(&mut self, sample: &Sample, name: &str, duration: u64) {
        let span = (
            sample.timestamp_ns,
            sample.timestamp_ns.saturating_add(duration),
        );
        let inside =
            |outer: (u64, u64), inner: (u64, u64)| outer.0 <= inner.0 && inner.1 <= outer.1;

        match name {
            "record" => {
                if self.submit.is_some_and(|submit| inside(submit, span)) {
                    self.take_from_submit(duration);
                }
                self.record = Some(span);
            }
            "submit" => {
                if let Some(record) = self.record.filter(|record| inside(span, *record)) {
                    self.take_from_submit(record.1 - record.0);
                }
                self.submit = Some(span);
            }
            _ => {}
        }
    }

    fn take_from_submit(&mut self, duration: u64) {
        let index = STAGES.iter().position(|stage| *stage == "submit");

        if let Some(Some(submit)) = index.map(|index| &mut self.pending.0[index]) {
            *submit = submit.saturating_sub(duration);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(
        name: &'static str,
        timestamp_ns: u64,
        duration_ns: Option<u64>,
        args: [u64; 4],
    ) -> Sample {
        Sample {
            name,
            timestamp_ns,
            duration_ns,
            args,
            thread: 0,
            counter: false,
        }
    }

    #[test]
    fn normal_compose_and_flip_stamp_flip_event_and_frame_callbacks() {
        let samples = [
            sample("compose", 90, Some(10), [0; 4]),
            sample("output-frame", 100, None, [7, 0, 16_000_000, 1]),
            sample("page-flip", 1_000, None, [7, 900, 3, 0]),
            sample("kms-frame-callbacks", 1_000, Some(40), [7, 0, 0, 0]),
        ];
        let mut builder = StageBuilder::new(&samples);
        let mut stamped = None;

        for sample in &samples {
            match builder.frame(sample, &HashMap::new()) {
                Some((_, stages)) => stamped = Some(stages),
                None => builder.observe(sample),
            }
        }

        let stages = stamped.unwrap();
        assert_eq!(stages.get("flip_event"), Some(100));
        assert_eq!(stages.get("frame_callbacks"), Some(40));
    }

    #[test]
    fn kernel_stamp_after_the_read_still_stamps_flip_event() {
        let samples = [
            sample("output-frame", 100, None, [7, 0, 16_000_000, 1]),
            sample("page-flip", 1_000, None, [7, 1_200, 3, 0]),
        ];
        let mut builder = StageBuilder::new(&samples);
        let (_, stages) = builder.frame(&samples[0], &HashMap::new()).unwrap();
        assert_eq!(stages.get("flip_event"), Some(0));
        assert_eq!(stages.get("frame_callbacks"), None);
    }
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

        // perf-ok: small fixed list (one entry per output)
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
