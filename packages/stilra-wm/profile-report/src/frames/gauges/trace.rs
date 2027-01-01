//! Input latency traced through the compositor, per stage and end to end, for keyboard and
//! mouse: device read, dispatch to the client, the client commit that answers it, render start,
//! render submit and present. Without a flip (headless) the trace ends at render submit; every
//! number from the headless or fake-KMS path is labelled `simulated`.

use super::{Device, comma, stats};
use std::{
    collections::HashSet,
    io::{self, Write},
};

/// Stages in order; the last needs a flip.
pub const STAGES: [&str; 5] = [
    "read_to_dispatch",
    "dispatch_to_commit",
    "commit_to_render",
    "render_to_submit",
    "submit_to_present",
];

/// Timestamps of one input answered by one frame. `present` is the flip.
pub(in crate::frames) struct Observation {
    pub device: Device,
    pub dispatch: u64,
    pub arrival: Option<u64>,
    pub received: u64,
    pub compose: Option<u64>,
    pub submit_end: Option<u64>,
    pub present: Option<u64>,
    pub simulated: bool,
}

#[derive(Default)]
struct PerDevice {
    end_to_end: Vec<u64>,
    stages: [Vec<u64>; 5],
}

#[derive(Default)]
pub(super) struct Trace {
    devices: [PerDevice; 2],
    counted: HashSet<u64>,
    flips: u64,
    submits: u64,
    simulated: bool,
}

impl Trace {
    /// The first frame that answers a dispatch; `None` times are unobserved stages.
    pub(super) fn observe(&mut self, one: &Observation) {
        let slot = match one.device {
            Device::Keyboard => 0,
            Device::Mouse => 1,
            Device::Other => return,
        };
        let Some(end) = one.present.or(one.submit_end.filter(|_| one.simulated)) else {
            return;
        };
        let start = one.arrival.unwrap_or(one.dispatch);

        if end < start || !self.counted.insert(one.dispatch) {
            return;
        }

        let span = |from: Option<u64>, to: Option<u64>| from.zip(to)?.1.checked_sub(from?);
        let values = [
            span(one.arrival, Some(one.dispatch)),
            span(Some(one.dispatch), Some(one.received)),
            span(Some(one.received), one.compose),
            span(one.compose, one.submit_end),
            span(one.submit_end, one.present),
        ];
        let device = &mut self.devices[slot];
        device.end_to_end.push(end - start);

        for (list, value) in device.stages.iter_mut().zip(values) {
            list.extend(value);
        }

        if one.present.is_some() {
            self.flips += 1;
        } else {
            self.submits += 1;
        }

        self.simulated |= one.simulated;
    }

    pub(super) fn write(&self, out: &mut impl Write) -> io::Result<()> {
        let end = match (self.flips, self.submits) {
            (_, 0) => "flip",
            (0, _) => "render-submit",
            _ => "mixed",
        };
        write!(
            out,
            r#","input_trace":{{"simulated":{},"end":"{end}""#,
            self.simulated
        )?;

        for (name, device) in ["keyboard", "mouse"].into_iter().zip(&self.devices) {
            write!(out, r#","{name}":{{"end_to_end":"#)?;
            stats(out, &device.end_to_end)?;
            out.write_all(br#","stages":{"#)?;

            for (index, (stage, values)) in STAGES.iter().zip(&device.stages).enumerate() {
                comma(out, index)?;
                write!(out, "\"{stage}\":")?;
                stats(out, values)?;
            }

            out.write_all(b"}}")?;
        }

        out.write_all(b"}")
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]
    use super::*;

    fn one(dispatch: u64, present: Option<u64>) -> Observation {
        Observation {
            device: Device::Keyboard,
            dispatch,
            arrival: Some(dispatch - 100),
            received: dispatch + 1_000,
            compose: Some(dispatch + 3_000),
            submit_end: Some(dispatch + 5_000),
            present,
            simulated: true,
        }
    }

    fn json(trace: &Trace) -> String {
        let mut out = Vec::new();
        trace.write(&mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn headless_input_ends_at_render_submit_and_is_labelled_simulated() {
        let mut trace = Trace::default();
        trace.observe(&one(1_000, None));
        let text = json(&trace);
        assert!(
            text.contains(r#""simulated":true,"end":"render-submit""#),
            "{text}"
        );
        assert!(
            text.contains(r#""end_to_end":{"n":1,"p50_ns":5100"#),
            "{text}"
        );
        assert!(
            text.contains(r#""read_to_dispatch":{"n":1,"p50_ns":100"#),
            "{text}"
        );
        assert!(
            text.contains(r#""dispatch_to_commit":{"n":1,"p50_ns":1000"#),
            "{text}"
        );
        assert!(
            text.contains(r#""commit_to_render":{"n":1,"p50_ns":2000"#),
            "{text}"
        );
        assert!(
            text.contains(r#""render_to_submit":{"n":1,"p50_ns":2000"#),
            "{text}"
        );
        assert!(
            text.contains(r#""submit_to_present":{"n":0,"p50_ns":null"#),
            "{text}"
        );
    }

    #[test]
    fn a_flip_extends_the_trace_and_a_dispatch_counts_once() {
        let mut trace = Trace::default();
        trace.observe(&one(1_000, Some(9_000)));
        trace.observe(&one(1_000, Some(20_000)));
        let text = json(&trace);
        assert!(text.contains(r#""end":"flip""#), "{text}");
        assert!(
            text.contains(r#""end_to_end":{"n":1,"p50_ns":8100"#),
            "{text}"
        );
        assert!(
            text.contains(r#""submit_to_present":{"n":1,"p50_ns":3000"#),
            "{text}"
        );
        assert!(text.contains(r#""mouse":{"end_to_end":{"n":0"#), "{text}");
    }

    #[test]
    fn real_submit_does_not_consume_a_later_flip() {
        let mut trace = Trace::default();
        let mut obs = one(1000, None);
        obs.simulated = false;
        trace.observe(&obs);
        obs.present = Some(9000);
        trace.observe(&obs);
        assert_eq!(trace.devices[0].end_to_end, [8100]);
    }

    #[test]
    fn other_devices_and_missing_ends_are_not_counted() {
        let mut trace = Trace::default();
        let mut other = one(1_000, None);
        other.device = Device::Other;
        trace.observe(&other);
        let mut open = one(2_000, None);
        open.submit_end = None;
        trace.observe(&open);
        assert!(json(&trace).contains(r#""keyboard":{"end_to_end":{"n":0"#));
    }
}
