//! Per-window cost statistics from compositor spans for the diagnosis layer.

mod identity;
pub mod ordered;
mod stats;

use crate::json::Value;
use crate::spanmap;
use std::collections::HashMap;

pub use ordered::Ordered;
pub use stats::{Buffer, Commit, Stage, Stats, window_stats};

const INSTANT_KINDS: &[&str] = &[
    "key-dispatch",
    "key-delivery-surface",
    "pointer-dispatch",
    "pointer-button-dispatch",
    "pointer-delivery-surface",
    "output-frame",
    "surface-owner",
    "surface-client",
    "surface-applied",
    "surface-buffer",
    "surface-buffer-geometry",
    "frame-surface",
    "profile-auto-trigger",
];

/// Python `name in diag_stats.KINDS` (spanmap SPANS | OPTIONAL | INSTANT_KINDS).
pub fn is_kind(name: &str) -> bool {
    spanmap::known(name)
        || spanmap::OPTIONAL.iter().any(|row| row.0 == name)
        || INSTANT_KINDS.contains(&name)
}

/// Python `round(x * 1000)` of a trace microsecond field: nanoseconds.
pub fn micros(value: &Value) -> i64 {
    match value {
        Value::Int(number) => number * 1000,
        other => (other.f() * 1000.0).round_ties_even() as i64,
    }
}

/// Event time in ns.
pub fn stamp(event: &Value) -> i64 {
    micros(&event["ts"])
}

const ARGS: [&str; 4] = ["arg0", "arg1", "arg2", "arg3"];

/// Python `event.get("args", {}).get(f"arg{index}", 0) or 0`.
pub fn arg(event: &Value, index: usize) -> &Value {
    static ZERO: Value = Value::Int(0);
    let value = event["args"].get(ARGS[index]);

    if value.truthy() { value } else { &ZERO }
}

/// [`arg`] as an integer key.
pub fn argi(event: &Value, index: usize) -> i128 {
    let value = arg(event, index);
    value.as_i128().unwrap_or_else(|| value.f() as i128)
}

/// Instants of one name in time order, with their stamps.
#[derive(Default)]
struct Instants<'a> {
    events: Vec<&'a Value>,
    stamps: Vec<i64>,
}

/// Time-sorted spans and instants of the compositor plus identity lookups.
pub struct Context<'a> {
    pub capture: &'a Value,
    pub session: &'a Value,
    pub samples: &'a [Value],
    pub frames: &'a [Value],
    pub spans: Vec<&'a Value>,
    instants: HashMap<&'a str, Instants<'a>>,
    pub start: i64,
    pub end: i64,
    /// Events before this were left in the recording or lost, so nothing says what ran.
    pub events_from: i64,
    pub main_tid: Option<&'a Value>,
    pub exclusive: Vec<i64>,
    pub starts: Vec<i64>,
    pub identities: Ordered<i128, Value>,
}

impl<'a> Context<'a> {
    pub fn new(
        events: &'a [crate::events::Event],
        capture: &'a Value,
        session: &'a Value,
        samples: &'a [Value],
        frames: &'a [Value],
    ) -> Self {
        let mut spans: Vec<(i64, &Value)> = events
            .iter()
            .map(|event| &**event)
            .filter(|event| event["ph"].s() == "X")
            .map(|event| (stamp(event), event))
            .collect();
        // perf-ok: stable order matters (ties keep input order)
        spans.sort_by(|a, b| {
            a.0.cmp(&b.0).then_with(|| {
                b.1["dur"]
                    .f()
                    .partial_cmp(&a.1["dur"].f())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        });
        let mut instants: HashMap<&str, Instants> = HashMap::new();

        for event in events.iter().filter(|event| event["ph"].s() != "X") {
            let row = instants.entry(event["name"].s()).or_default();
            row.events.push(event);
            row.stamps.push(stamp(event));
        }

        for row in instants.values_mut() {
            let mut pairs: Vec<(i64, &Value)> = row
                .stamps
                .iter()
                .copied()
                .zip(row.events.iter().copied())
                .collect();
            // perf-ok: stable order matters (ties keep input order)
            pairs.sort_by_key(|pair| pair.0);
            row.stamps = pairs.iter().map(|pair| pair.0).collect();
            row.events = pairs.into_iter().map(|pair| pair.1).collect();
        }

        let first = spans
            .iter()
            .map(|pair| pair.0)
            .chain(instants.values().flat_map(|row| row.stamps.iter().copied()))
            .min();
        let start = match capture["start_mono_ns"].i() {
            0 => first.unwrap_or(0),
            value => value,
        };

        let end = start + capture["duration_ns"].i();
        let starts: Vec<i64> = spans.iter().map(|pair| pair.0).collect();
        let spans: Vec<&Value> = spans.into_iter().map(|pair| pair.1).collect();
        let main_tid = main_thread(&spans);
        let exclusive = stats::exclusive_times(&spans, &starts);
        let mut context = Context {
            capture,
            session,
            samples,
            frames,
            spans,
            instants,
            start,
            end,
            events_from: capture["events_from_ns"].i(),
            main_tid,
            exclusive,
            starts,
            identities: Ordered::default(),
        };

        context.identities = identity::build(&context);
        context
    }

    /// Indexes of spans starting in [begin, end).
    pub fn window_spans(&self, begin: i64, end: i64) -> std::ops::Range<usize> {
        self.starts.partition_point(|&stamp| stamp < begin)
            ..self.starts.partition_point(|&stamp| stamp < end)
    }

    /// Instants named `name` stamped in [begin, end).
    pub fn window_instants(&self, name: &str, begin: i64, end: i64) -> &[&'a Value] {
        match self.instants.get(name) {
            Some(row) => {
                let low = row.stamps.partition_point(|&stamp| stamp < begin);
                let high = row.stamps.partition_point(|&stamp| stamp < end);
                &row.events[low..high.max(low)]
            }
            None => &[],
        }
    }

    /// All instants named `name` in time order.
    pub fn instants(&self, name: &str) -> &[&'a Value] {
        self.instants
            .get(name)
            .map_or(&[], |row| row.events.as_slice())
    }

    pub fn instant_names(&self) -> impl Iterator<Item = &str> {
        self.instants.keys().copied()
    }

    pub fn instant_count(&self) -> usize {
        self.instants.values().map(|row| row.events.len()).sum()
    }

    pub fn is_main(&self, span: &Value) -> bool {
        self.main_tid.is_some_and(|tid| span["tid"] == *tid)
    }

    /// Highest output refresh in Hz, None without one.
    pub fn refresh_hz(&self) -> Option<f64> {
        self.session["outputs"]
            .items()
            .iter()
            .filter(|output| output["refresh_mhz"].truthy())
            .map(|output| output["refresh_mhz"].f() / 1000.0)
            .fold(None, |best: Option<f64>, value| match best {
                Some(current) if value <= current => Some(current),
                _ => Some(value),
            })
    }

    pub fn identify(&self, surface: i128) -> Value {
        match self.identities.get(&surface) {
            Some(row) => row.clone(),
            None => {
                let label = format!("? #{surface}");
                crate::obj! { "surface" => Value::from(surface), "label" => label }
            }
        }
    }
}

/// Python `Counter(tid of event-handler spans).most_common(1)`.
fn main_thread<'a>(spans: &[&'a Value]) -> Option<&'a Value> {
    let mut counts: Vec<(&Value, usize)> = Vec::new();

    for span in spans
        .iter()
        .filter(|span| span["name"].s() == "event-handler")
    {
        let tid = &span["tid"];

        match counts.iter_mut().find(|row| row.0 == tid) {
            Some(row) => row.1 += 1,
            None => counts.push((tid, 1)),
        }
    }

    let mut best: Option<(&Value, usize)> = None;

    for row in counts {
        if best.is_none_or(|current| row.1 > current.1) {
            best = Some(row);
        }
    }

    best.map(|row| row.0)
}
