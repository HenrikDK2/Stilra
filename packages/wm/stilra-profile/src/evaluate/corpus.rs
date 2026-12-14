//! Synthetic captures with one injected defect each (port of `scripts/profile/corpus.py`).
//!
//! The events use the real trace names and argument layouts from
//! docs/architecture/trace-contract.md, so a report regression shows here. Number types follow
//! the Python corpus: event `ts`/`dur` are floats (ns / 1000), arguments are integers.

use crate::json::{Dict, Value};
use crate::obj;

pub(super) const MS: i64 = 1_000_000;
pub(super) const T0: i64 = 10_000_000_000;
pub(super) const PID: i64 = 1000;
pub(super) const REFRESH_NS: i64 = 8_333_333;
const MAIN: i64 = 100;

/// One synthetic capture: trace events, presented frames and resource samples.
pub(super) struct Trace {
    pub seconds: i64,
    pub events: Vec<Value>,
    pub frames: Vec<Value>,
    pub samples: Vec<Value>,
    pub overwritten: i64,
    pub collector_cpu: f64,
}

/// `Trace.commits` arguments; [`Commits::new`] holds the Python defaults.
pub(super) struct Commits {
    pub surface: i64,
    pub rate: f64,
    pub dur: i64,
    pub begin: i64,
    pub end: Option<f64>,
    pub kind: i64,
    pub size: (i64, i64),
    pub damage: f64,
    pub pid: i64,
}

impl Commits {
    pub fn new(surface: i64, rate: f64, dur: i64) -> Self {
        Self {
            surface,
            rate,
            dur,
            begin: 0,
            end: None,
            kind: 1,
            size: (2560, 1440),
            damage: 0.5,
            pid: 5490,
        }
    }
}

/// `{"arg0": .., "arg3": ..}`, padded with zeros.
fn args(values: &[i64]) -> Value {
    let mut dict = Dict::new();

    for index in 0..4 {
        dict.insert(
            format!("arg{index}"),
            values.get(index).copied().unwrap_or(0),
        );
    }

    Value::Dict(dict)
}

/// Python `(T0 + at) / 1000`.
pub(super) fn stamp(at: i64) -> f64 {
    (T0 + at) as f64 / 1000.0
}

impl Trace {
    pub fn new(seconds: i64) -> Self {
        Self {
            seconds,
            events: Vec::new(),
            frames: Vec::new(),
            samples: Vec::new(),
            overwritten: 0,
            collector_cpu: 0.1,
        }
    }

    fn end_or_capture(&self, end: Option<f64>) -> f64 {
        end.unwrap_or(self.seconds as f64 * 1e9)
    }

    pub fn span(&mut self, name: &str, at: i64, dur: i64, values: &[i64]) {
        self.events.push(obj! {
            "name" => name,
            "ph" => "X",
            "ts" => stamp(at),
            "dur" => dur as f64 / 1000.0,
            "pid" => PID,
            "tid" => MAIN,
            "args" => args(values),
        });
    }

    pub fn mark(&mut self, name: &str, at: i64, values: &[i64]) {
        self.events.push(obj! {
            "name" => name,
            "ph" => "i",
            "ts" => stamp(at),
            "pid" => PID,
            "tid" => MAIN,
            "args" => args(values),
        });
    }

    pub fn wake(&mut self, at: i64, dur: i64, token: i64) {
        self.span("event-handler", at, dur, &[token]);
    }

    /// `frames_at(rate)` with the Python defaults.
    pub fn frames(&mut self, rate: f64) {
        self.frames_at(rate, None, 300_000, &[]);
    }

    /// Python `frames_at(rate, 0, end, compose, nest)` (every case starts at 0).
    pub fn frames_at(&mut self, rate: f64, end: Option<f64>, compose: i64, nest: &[(&str, f64)]) {
        let end = self.end_or_capture(end);
        let step = 1e9 / rate;
        let mut at = 0.0;
        let mut frame = self.frames.len() as i64;

        while at < end {
            let start = at as i64;
            self.wake(start, compose + 100_000, 100);
            self.span("compose", start + 50_000, compose, &[]);

            for (name, share) in nest {
                self.span(name, start + 60_000, (compose as f64 * share) as i64, &[]);
            }

            self.mark("output-frame", start, &[frame, 1, REFRESH_NS, 0]);
            frame += 1;
            at += step;
        }
    }

    pub fn commits(&mut self, spec: &Commits) {
        let end = self.end_or_capture(spec.end);
        let step = 1e9 / spec.rate;
        let mut at = (spec.begin + 7 * spec.surface % 1000 * 1000) as f64;
        let (width, height) = spec.size;
        let area = width * height;
        self.mark(
            "surface-owner",
            spec.begin,
            &[spec.surface, spec.pid, 77, 0],
        );

        while at < end {
            let start = at as i64;
            let format = spec.kind | (0x3432_5258 << 32);
            let damaged = (area as f64 * spec.damage) as i64;
            self.wake(start, spec.dur + 20_000, 100);
            self.mark(
                "surface-buffer",
                start,
                &[spec.surface, format, 0, width << 32 | height],
            );
            self.mark(
                "surface-buffer-geometry",
                start,
                &[spec.surface, 0, damaged, 0],
            );
            self.span(
                "client-commit",
                start + 10_000,
                spec.dur,
                &[spec.surface, spec.pid, 0, 1],
            );
            at += step;
        }
    }

    pub fn keys(&mut self, rate: f64, begin: f64, end: f64, surfaces: &[i64]) {
        let step = 1e9 / rate;
        let mut at = begin;
        let mut index: i64 = 0;

        while at < end {
            let start = at as i64;
            let target = surfaces[index as usize % surfaces.len()];
            self.mark("key-dispatch", start, &[30 + index, 1, start, 0]);
            self.mark(
                "key-delivery-surface",
                start,
                &[target, 30 + index, index, start],
            );
            at += step;
            index += 1;
        }
    }
}
