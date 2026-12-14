//! Per-surface compositor and GPU cost (gpu_clients.client_summary, client_totals, buffer_info).

use super::{PATHS, SETUP, gpu_pass};
use crate::json::{Dict, Value};
use crate::surface_report::{self, Blank, Counter};
use crate::{num, py};
use std::collections::HashMap;

const GPU_SURFACE: &[&str] = &[
    "gpu-scene-surface",
    "gpu-dmabuf-color",
    "gpu-upload-surface",
];
const UPLOADS: &[&str] = &["surface-full-upload", "surface-damage-upload"];
const WARN: &[&str] = &["readback", "full-upload", "cpu-conversion"];

fn int(value: &Value) -> i128 {
    value.as_i128().unwrap_or(0)
}

/// Decode the four little-endian format bytes, replacing non-ASCII bytes.
pub(crate) fn fourcc(code: u32) -> String {
    code.to_le_bytes()
        .iter()
        .map(|&byte| {
            if byte < 0x80 {
                char::from(byte)
            } else {
                '\u{FFFD}'
            }
        })
        .collect()
}

/// gpu_clients.buffer_info: the decoded `surface-buffer` event.
pub fn buffer_info(args: &Value) -> Dict {
    let packed = int(&args["arg1"]);
    let size = int(&args["arg3"]);

    let kind = match packed & 0xFF {
        1 => Value::from("shm"),
        2 => Value::from("dmabuf"),
        3 => Value::from("single-pixel"),
        _ => Value::Null,
    };

    let code = (packed >> 32) as u32;
    let format = fourcc(code);
    let mut out = Dict::new();
    out.insert("type", kind);
    out.insert("format", format);
    out.insert("modifier", &args["arg2"]);
    out.insert("width", size.div_euclid(1 << 32));
    out.insert("height", size.rem_euclid(1 << 32));

    out
}

fn buffer_geometry(buffer: &mut Dict, args: &Value) {
    let area = num::mul(
        buffer.get("width").unwrap_or(&Value::Null),
        buffer.get("height").unwrap_or(&Value::Null),
    );
    let packed = int(&args["arg1"]);
    let flags = int(&args["arg3"]);

    let damage = if area.truthy() {
        Value::Float(100.0 * args["arg2"].f() / area.f())
    } else {
        Value::Int(0)
    };
    buffer.insert("buffer_scale", packed.div_euclid(1 << 32));
    buffer.insert("output_scale", packed.rem_euclid(1 << 32) as f64 / 120.0);
    buffer.insert("damage_percent", damage);
    buffer.insert("viewport_source", flags & 1 != 0);
    buffer.insert("viewport_destination", flags & 2 != 0);
    buffer.insert("color_managed", flags & 4 != 0);
}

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
    counts: Counter<String>,
    seconds: HashMap<&'static str, Vec<f64>>,
    cpu: Vec<(i64, i64)>,
    gpu_ns: i128,
    client_id: Option<String>,
    buffer: Option<Dict>,
    blank: Blank,
}

impl Row {
    fn steady(&self, path: &'static str) -> bool {
        let seconds = self.seconds.get(path).map_or(&[][..], Vec::as_slice);
        self.counts.get(&path.to_owned()) >= 3
            && seconds.len() >= 2
            && seconds[seconds.len() - 1] - seconds[0] >= 0.1
    }
}

fn per_second(counts: &Counter<String>, duration: f64) -> Dict {
    if duration == 0.0 {
        return Dict::new();
    }

    counts
        .entries
        .iter()
        .map(|(path, count)| (path.clone(), Value::Float(*count as f64 / duration)))
        .collect()
}

fn counts_dict(counts: &Counter<String>) -> Dict {
    counts
        .entries
        .iter()
        .map(|(path, count)| (path.clone(), Value::from(*count)))
        .collect()
}

pub fn client_summary(events: &[crate::events::Event], surfaces: &Value, duration: f64) -> Value {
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
    let mut ordered: Vec<&Value> = events.iter().map(|event| &**event).collect();
    ordered.sort_by(|a, b| {
        a["ts"]
            .f()
            .partial_cmp(&b["ts"].f())
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    for event in ordered {
        let name = event["name"].s();

        let key = if GPU_SURFACE.contains(&name) && gpu_pass(event) {
            int(&event["args"]["arg3"])
        } else if PATHS.contains(&name) || SETUP.contains(&name) {
            int(&event["args"]["arg0"])
        } else {
            continue;
        };
        let row = rows.entry(key).or_insert_with(|| {
            keys.push(key);
            Row::default()
        });
        observe(row, event);
    }

    let mut result: Vec<(i128, Value)> = Vec::new();

    for key in keys {
        let mut row = rows.remove(&key).expect("slot created");
        let mut out = Dict::new();
        out.insert("surface_id", key);
        out.insert("client_id", row.client_id.clone());
        out.insert("app_id", apps.get(&key).cloned().unwrap_or_default());
        let cpu = span_union(&mut row.cpu);
        out.insert("wm_cpu_ns", cpu);
        out.insert("gpu_ns", row.gpu_ns);
        out.insert("counts", counts_dict(&row.counts));
        out.insert("per_second", per_second(&row.counts, duration));
        out.insert("buffer", row.buffer.clone());
        out.extend(surface_report::evidence(&mut row.blank, end_us));
        let warnings: Vec<Value> = WARN
            .iter()
            .filter(|path| row.steady(path))
            .map(|path| Value::from(*path))
            .collect();
        out.insert("warnings", warnings);
        result.push((i128::from(cpu) + row.gpu_ns, Value::Dict(out)));
    }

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
        "surface-client" => row.client_id = Some(format!("{:016x}", int(&args["arg1"]))),
        "surface-buffer" => {
            let buffer = buffer_info(args);

            if let Some(kind) = buffer.get("type").and_then(Value::as_str) {
                row.counts.add(format!("buffer-{kind}"), 1);
            }

            row.buffer = Some(buffer);
        }
        "surface-buffer-geometry" => {
            if let Some(buffer) = row.buffer.as_mut() {
                buffer_geometry(buffer, args);
            }
        }
        _ if surface_report::EVENTS.contains(&name) => {
            surface_report::observe(&mut row.blank, name, args, event["ts"].f());
        }
        "surface-scene" => {}
        _ => {
            let path = if name == "surface-applied" {
                "commit"
            } else {
                name.strip_prefix("surface-").unwrap_or(name)
            };
            row.counts.add(path.to_owned(), 1);

            if let Some(warn) = WARN.iter().find(|warn| **warn == path) {
                row.seconds
                    .entry(warn)
                    .or_default()
                    .push(event["ts"].f() / 1e6);
            }

            if UPLOADS.contains(&name) {
                surface_report::upload(&mut row.blank.upload, args);
            }
        }
    }

    if event["ph"].s() == "X" {
        let start = py::round0(event["ts"].f() * 1000.0);
        row.cpu
            .push((start, start + py::round0(event["dur"].f() * 1000.0)));
    }
}

pub fn client_totals(surfaces: &Value, duration: f64) -> Value {
    let mut clients: Vec<(String, Counter<String>)> = Vec::new();

    for surface in surfaces.items() {
        let Some(client) = surface["client_id"]
            .as_str()
            .filter(|client| !client.is_empty())
        else {
            continue;
        };
        let index = clients
            .iter()
            .position(|(name, _)| name == client)
            .unwrap_or_else(|| {
                clients.push((client.to_owned(), Counter::default()));
                clients.len() - 1
            });

        for (path, count) in surface["counts"].entries() {
            clients[index].1.add(path.to_string(), int(count));
        }
    }

    let mut out = Dict::new();

    for (client, counts) in clients {
        let mut row = Dict::new();
        row.insert("counts", counts_dict(&counts));
        row.insert("per_second", per_second(&counts, duration));
        out.insert(client, row);
    }

    Value::Dict(out)
}
