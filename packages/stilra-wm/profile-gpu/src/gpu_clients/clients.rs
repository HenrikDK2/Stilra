//! Per-surface compositor and GPU cost rows (gpu_clients.client_summary).

use super::{PATHS, SETUP, gpu_pass};
use crate::json::{Dict, Value};
use crate::obj;
use crate::py::int;
use crate::surface_report::{self, Blank};
use std::collections::HashMap;

const GPU_SURFACE: &[&str] = &[
    "gpu-scene-surface",
    "gpu-dmabuf-color",
    "gpu-upload-surface",
];

fn span_union(intervals: &mut [(i64, i64)]) -> i64 {
    intervals.sort_unstable();
    let (mut total, mut end) = (0, 0);

    for &(start, stop) in intervals.iter() {
        total += (stop - start.max(end)).max(0);
        end = end.max(stop);
    }

    total
}

#[derive(Default)]
struct Row {
    full_uploads: i128,
    damage_uploads: i128,
    cpu: Vec<(i64, i64)>,
    gpu_ns: i128,
    /// Width and height of the latest `surface-buffer`.
    buffer: Option<(i128, i128)>,
    blank: Blank,
}

/// Surface rows, costliest first: the observed upload counts, buffer size and per-surface evidence.
pub fn client_summary(events: &[crate::events::Event], surfaces: &Value) -> Value {
    let mut apps: HashMap<i128, Value> = HashMap::new();

    for row in surfaces.items() {
        apps.insert(int(&row["surface_id"]), row["app_id"].clone());
    }

    let mut keys: Vec<i128> = Vec::new();
    let mut rows: HashMap<i128, Row> = HashMap::new();
    let end_us = events
        .iter()
        .map(|event| event["ts"].f())
        .reduce(f64::max)
        .unwrap_or(0.0);
    let ordered = surface_events(events);
    for (key, event) in ordered {
        let row = rows.entry(key).or_insert_with(|| {
            keys.push(key);
            Row::default()
        });
        observe(row, event);
    }

    let mut result: Vec<(i128, Value)> = Vec::new();

    for key in keys {
        let mut row = rows.remove(&key).expect("slot created");
        let cpu = span_union(&mut row.cpu);
        let buffer = row.buffer.map_or(Value::Null, |(width, height)| {
            obj! { "width" => width, "height" => height }
        });
        let mut out = Dict::new();
        out.insert("surface_id", key);
        out.insert("app_id", apps.get(&key).cloned().unwrap_or_default());
        out.insert(
            "counts",
            obj! { "full-upload" => row.full_uploads, "damage-upload" => row.damage_uploads },
        );
        out.insert("buffer", buffer);
        out.extend(surface_report::evidence(&mut row.blank, end_us));
        result.push((i128::from(cpu) + row.gpu_ns, Value::Dict(out)));
    }

    // perf-ok: stable order matters (ties keep input order)
    result.sort_by_key(|(cost, _)| -cost);

    Value::List(result.into_iter().map(|(_, row)| row).collect())
}

fn observe(row: &mut Row, event: &Value) {
    let name = event["name"].s();
    let args = &event["args"];

    if GPU_SURFACE.contains(&name) && gpu_pass(event) {
        row.gpu_ns += int(&args["arg1"]);

        if name == "gpu-upload-surface" {
            row.blank.upload.add("gpu_copy_ns", int(&args["arg1"]));
        }

        return;
    }

    match name {
        "surface-buffer" => {
            let size = int(&args["arg3"]);
            row.buffer = Some((size.div_euclid(1 << 32), size.rem_euclid(1 << 32)));
        }
        _ if surface_report::EVENTS.contains(&name) => {
            surface_report::observe(&mut row.blank, name, args, event["ts"].f());
        }
        "surface-full-upload" | "surface-damage-upload" => {
            if name == "surface-full-upload" {
                row.full_uploads += 1;
            } else {
                row.damage_uploads += 1;
            }

            surface_report::upload(&mut row.blank.upload, args);
        }
        _ => {}
    }

    if event["ph"].s() == "X" {
        let start = crate::py::round0(event["ts"].f() * 1000.0);
        row.cpu
            .push((start, start + crate::py::round0(event["dur"].f() * 1000.0)));
    }
}

fn surface_events(events: &[crate::events::Event]) -> Vec<(i128, &Value)> {
    let mut ordered: Vec<_> = events
        .iter()
        .filter_map(|event| {
            let name = event["name"].s();
            let key = if GPU_SURFACE.contains(&name) && gpu_pass(event) {
                int(&event["args"]["arg3"])
            } else if PATHS.contains(&name) || SETUP.contains(&name) {
                int(&event["args"]["arg0"])
            } else {
                return None;
            };
            Some((key, &**event))
        })
        .collect();
    // perf-ok: stable order matters (ties keep input order)
    ordered.sort_by(|a, b| crate::num::cmp(&a.1["ts"], &b.1["ts"]));
    ordered
}
#[test]
fn sort_input_excludes_unrelated_jobs() {
    let events = [
        "gpu-job-fence",
        "surface-buffer",
        "gpu-job-dependency",
        "surface-applied",
    ]
    .map(|name| std::rc::Rc::new(obj! {"name"=>name,"ts"=>3,"args"=>obj!{"arg0"=>7}}));
    let ordered = surface_events(&events);
    assert_eq!(
        ordered
            .iter()
            .map(|(_, event)| event["name"].s())
            .collect::<Vec<_>>(),
        ["surface-buffer", "surface-applied"]
    );
}
