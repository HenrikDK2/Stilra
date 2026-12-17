use std::io::{self, Write};

use stilra_trace::profile::{Sample, json_string};

use super::{
    STAGES, Stages,
    gauges::{Gauges, Observation},
    optional,
    surfaces::{Commits, Surfaces},
    timeline::Timeline,
};

pub(super) struct Rows<'a> {
    pub(super) outputs: &'a [(u64, String)],
    pub(super) surfaces: Surfaces<'a>,
    pub(super) timeline: Timeline<'a>,
    pub(super) gauges: Gauges,
}

impl Rows<'_> {
    pub(super) fn write(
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

        let pacing = self
            .timeline
            .write(out, sample, flip, stages.get("compose"), &commits)?;

        if let Some(flip) = flip {
            let presented = flip.args[1];
            self.gauges
                .present(output, refresh_ns, presented, flip.args[2], pacing);

            if let Some((device, dispatch)) = commits.input_source
                && let Some(latency) = commits.input.and_then(|at| presented.checked_sub(at))
            {
                self.gauges.input(device, dispatch, latency);
            }
        }

        self.trace_input(frame, &commits, flip);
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

impl Rows<'_> {
    /// Feeds the input trace with the input a frame answers, ending at its flip or render submit.
    fn trace_input(&mut self, frame: u64, commits: &Commits, flip: Option<&Sample>) {
        let Some((device, dispatch)) = commits.input_source else {
            return;
        };
        let Some(received) = commits.input_received else {
            return;
        };
        let (compose, submit_end, simulated) = self.timeline.render(frame);
        self.gauges.trace(&Observation {
            device,
            dispatch,
            arrival: commits.input_arrival,
            received,
            compose,
            submit_end,
            present: flip.map(|event| event.args[1]),
            simulated,
        });
    }
}
