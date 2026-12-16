//! `window_stats`, `exclusive_times` and `buffer_stats`.

use super::{Context, Ordered, arg, argi, micros, stamp};
use crate::json::{Dict, Value};
use crate::obj;
use crate::spanmap;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default)]
pub struct Stage {
    pub cpu: i64,
    pub wait: i64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Commit {
    pub count: i64,
    pub total: i64,
    pub max: i64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Upload {
    pub count: i64,
    pub full: i64,
    pub total: i64,
}

#[derive(Clone, Debug)]
pub struct Buffer {
    pub kind: &'static str,
    pub area_px: i128,
    pub mean_damage_px: f64,
    pub full_share: f64,
    pub samples: i64,
}

impl Buffer {
    pub fn to_dict(&self) -> Dict {
        let mut dict = Dict::new();
        dict.insert("kind", self.kind);
        dict.insert("area_px", self.area_px);
        dict.insert("mean_damage_px", self.mean_damage_px);
        dict.insert("full_share", self.full_share);
        dict.insert("samples", self.samples);

        dict
    }
}

/// Cost by stage, kind and surface inside [begin, end) on the main thread.
#[derive(Clone, Debug)]
pub struct Stats {
    pub begin: i64,
    pub end: i64,
    pub seconds: f64,
    pub busy_ns: i64,
    pub busy_cpu: f64,
    pub stages: Ordered<&'static str, Stage>,
    pub names: Ordered<String, i64>,
    pub commits: Ordered<i128, Commit>,
    pub uploads: Ordered<i128, Upload>,
    pub buffers: Ordered<i128, Buffer>,
    pub frames: i64,
}

fn keyed<K: ToString + std::hash::Hash + Eq + Clone, V>(
    rows: &Ordered<K, V>,
    convert: impl Fn(&V) -> Value,
) -> Value {
    Value::Dict(
        rows.iter()
            .map(|(key, value)| (key.to_string(), convert(value)))
            .collect(),
    )
}

impl Stats {
    pub fn to_value(&self) -> Value {
        obj! {
            "begin" => self.begin,
            "end" => self.end,
            "seconds" => self.seconds,
            "busy_ns" => self.busy_ns,
            "busy_cpu" => self.busy_cpu,
            "stages" => keyed(&self.stages, |row| obj! { "cpu" => row.cpu, "wait" => row.wait }),
            "names" => keyed(&self.names, |&value| Value::from(value)),
            "commits" => keyed(&self.commits, |row| {
                obj! { "count" => row.count, "total" => row.total, "max" => row.max }
            }),
            "uploads" => keyed(&self.uploads, |row| {
                obj! { "count" => row.count, "full" => row.full, "total" => row.total }
            }),
            "buffers" => keyed(&self.buffers, |row| Value::Dict(row.to_dict())),
            "frames" => self.frames,
        }
    }
}

fn tid_key(span: &Value) -> i128 {
    span["tid"].as_i128().unwrap_or(i128::MIN)
}

/// Self time per span: duration minus nested children on the same thread.
pub fn exclusive_times(spans: &[&Value], starts: &[i64]) -> Vec<i64> {
    let mut times = vec![0; spans.len()];
    let mut stacks: HashMap<i128, Vec<(usize, i64)>> = HashMap::new();

    for (index, span) in spans.iter().enumerate() {
        let begin = starts[index];
        let end = begin + micros(&span["dur"]);
        let stack = stacks.entry(tid_key(span)).or_default();

        while stack.last().is_some_and(|top| top.1 <= begin) {
            stack.pop();
        }

        times[index] = end - begin;

        if let Some(&(parent, parent_end)) = stack.last()
            && end <= parent_end
        {
            times[parent] -= end - begin;
        }

        stack.push((index, end));
    }

    times
}

/// Python `window_stats(context, begin, end)`.
pub fn window_stats(context: &Context, begin: i64, end: i64) -> Stats {
    let seconds = ((end - begin) as f64 / 1e9).max(1e-9);
    let mut stats = Stats {
        begin,
        end,
        seconds,
        busy_ns: 0,
        busy_cpu: 0.0,
        stages: Ordered::default(),
        names: Ordered::default(),
        commits: Ordered::default(),
        uploads: Ordered::default(),
        buffers: buffer_stats(context, begin, end),
        frames: context.window_instants("output-frame", begin, end).len() as i64,
    };

    for index in context.window_spans(begin, end) {
        let span = context.spans[index];
        let name = span["name"].s();
        let kind = spanmap::kind(name);
        let own = context.exclusive[index].max(0);
        let full = micros(&span["dur"]);
        let main = context.is_main(span);

        if main && name == "event-handler" {
            stats.busy_ns += full;
        }

        if main && let (Some(kind @ ("cpu" | "wait")), Some(stage)) = (kind, spanmap::stage(name)) {
            let row = stats.stages.entry(stage, Stage::default);

            if kind == "cpu" {
                row.cpu += own;
            } else {
                row.wait += own;
            }

            *stats.names.entry(name.to_owned(), || 0) += own;
        }

        if name == "client-commit" {
            let row = stats.commits.entry(argi(span, 0), Commit::default);
            row.count += 1;
            row.total += full;
            row.max = row.max.max(full);
        }

        if name == "surface-full-upload" || name == "surface-damage-upload" {
            let row = stats.uploads.entry(argi(span, 0), Upload::default);
            row.count += 1;
            row.full += i64::from(name == "surface-full-upload");
            row.total += full;
        }
    }

    stats.busy_cpu = stats.busy_ns as f64 / 1e9 / seconds;

    stats
}

#[derive(Default)]
struct Damage {
    samples: i64,
    damage: i128,
    full: i64,
}

/// Per surface: buffer kind, area, mean damaged pixels and full-damage share.
fn buffer_stats(context: &Context, begin: i64, end: i64) -> Ordered<i128, Buffer> {
    let mut area: HashMap<i128, i128> = HashMap::new();
    let mut kinds: HashMap<i128, i128> = HashMap::new();
    let mut rows: Ordered<i128, Damage> = Ordered::default();
    let mut events: Vec<&Value> = context
        .window_instants("surface-buffer", begin, end)
        .to_vec();
    events.extend_from_slice(context.window_instants("surface-buffer-geometry", begin, end));
    // perf-ok: stable order matters (ties keep input order)
    events.sort_by_key(|event| stamp(event));

    for event in events {
        let surface = argi(event, 0);

        if event["name"].s() == "surface-buffer" {
            let packed = argi(event, 3);
            kinds.insert(surface, argi(event, 1) & 0xFFFF_FFFF);
            area.insert(surface, (packed >> 32) * (packed & 0xFFFF_FFFF));
        } else if let Some(&size) = area.get(&surface).filter(|&&size| size != 0) {
            let damage = arg(event, 2);
            let row = rows.entry(surface, Damage::default);
            row.samples += 1;
            row.damage += damage.as_i128().unwrap_or(0);
            row.full += i64::from(damage.f() >= 0.95 * size as f64);
        }
    }

    let mut out = Ordered::default();

    for (surface, row) in rows.iter() {
        let kind = match kinds.get(surface) {
            Some(1) => "shm",
            Some(2) => "dmabuf",
            Some(3) => "solid",
            _ => "unknown",
        };

        out.insert(
            *surface,
            Buffer {
                kind,
                area_px: area[surface],
                mean_damage_px: row.damage as f64 / row.samples as f64,
                full_share: row.full as f64 / row.samples as f64,
                samples: row.samples,
            },
        );
    }

    out
}
