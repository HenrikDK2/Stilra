//! `analyze_services`: join observed service stages in one validated monotonic capture.

use crate::json::Value;
use crate::{num, obj, py};
use std::cmp::Ordering;
use std::collections::HashMap;

/// One record with a serial standing in for Python object identity (`row is not starts[0]`).
#[derive(Clone)]
struct Row {
    serial: usize,
    value: Value,
}

/// A Python `defaultdict(list)` keyed by a hashable rendering of a tuple, in insertion order.
struct Groups {
    index: HashMap<String, usize>,
    rows: Vec<(String, Vec<Row>)>,
}

impl Groups {
    fn new() -> Self {
        Self {
            index: HashMap::new(),
            rows: Vec::new(),
        }
    }

    fn slot(&mut self, key: String) -> &mut Vec<Row> {
        let next = self.rows.len();
        let position = *self.index.entry(key.clone()).or_insert(next);

        if position == next {
            self.rows.push((key, Vec::new()));
        }

        &mut self.rows[position].1
    }

    fn get(&self, key: &str) -> &[Row] {
        self.index
            .get(key)
            .map_or(&[], |position| &self.rows[*position].1)
    }
}

/// Hashable rendering of one tuple member, with Python's `1 == 1.0` equality.
fn part(value: &Value) -> String {
    match value.as_i128() {
        Some(number) if value.is_number() => number.to_string(),
        _ => py::repr(value),
    }
}

fn key(values: &[&Value]) -> String {
    values
        .iter()
        .map(|value| part(value))
        .collect::<Vec<_>>()
        .join("\u{1f}")
}

fn service_key(row: &Value) -> String {
    key(&[&row["pid"], &row["process_start_ticks"]])
}

fn time(row: &Row) -> &Value {
    &row.value["timestamp_ns"]
}

fn by_time(left: &Row, right: &Row) -> Ordering {
    num::cmp(time(left), time(right))
}

/// Python `service_latency(origin, target)`.
fn latency(origin: &Value, target: &Value) -> Value {
    let bounds = [&origin["uncertainty_ns"], &target["uncertainty_ns"]];

    if bounds
        .iter()
        .any(|bound| !matches!(bound, Value::Int(number) if *number >= 0))
    {
        return Value::Null;
    }

    let elapsed = num::sub(&target["timestamp_ns"], &origin["timestamp_ns"]);
    let uncertainty = num::add(bounds[0], bounds[1]);

    if num::cmp(&elapsed, &uncertainty).is_gt() {
        elapsed
    } else {
        Value::Null
    }
}

fn positive(value: &Value) -> bool {
    value.is_number() && value.f() > 0.0
}

fn earliest(rows: &[Row]) -> Option<&Row> {
    rows.iter().fold(None, |best, row| match best {
        Some(current) if by_time(row, current) != Ordering::Less => Some(current),
        _ => Some(row),
    })
}

struct Joins(Vec<Value>);

impl Joins {
    fn connect(&mut self, origin: &Value, target: &Value) {
        let elapsed = latency(origin, target);

        if !elapsed.is_null() {
            self.0
                .push(obj! { "origin" => origin, "target" => target, "latency_ns" => elapsed });
        }
    }
}

struct Index {
    requests: Groups,
    wire: Groups,
    startup: Groups,
    overlay: Groups,
    visible: Groups,
    wallpaper: Groups,
    serial: usize,
}

impl Index {
    fn row(&mut self, value: Value) -> Row {
        self.serial += 1;
        Row {
            serial: self.serial,
            value,
        }
    }

    fn file(&mut self, row: Value) {
        let kind = row["kind"].s().to_owned();
        let args = row["args"].clone();
        let service = service_key(&row);
        let request = |family: &str| {
            key(&[
                &Value::from(family),
                &row["pid"],
                &row["process_start_ticks"],
                &args["arg0"],
            ])
        };

        if kind == "service:wayland-connect" {
            let row = self.row(row);
            self.startup.slot(service).push(row);
        } else if kind == "service:overlay-show" {
            let row = self.row(row);
            self.overlay.slot(service).push(row);
        } else if matches!(
            kind.as_str(),
            "service:capture-ready" | "service:portal-frame-ready"
        ) {
            let slot = key(&[&args["arg1"], &args["arg2"], &args["arg3"]]);
            let row = self.row(row);
            self.wire.slot(slot).push(row);
        } else if matches!(
            kind.as_str(),
            "service:wallpaper-prepare" | "service:image-read" | "service:image-decode"
        ) {
            if args.has("trace_lane") {
                let slot = format!("{service}\u{1e}{}", part(&args["trace_lane"]));
                let row = self.row(row);
                self.wallpaper.slot(slot).push(row);
            }
        } else if kind == "service:minute-clock-fire" && positive(args.get("arg0")) {
            let slot = request("clock");
            let mut deadline = row.clone();
            deadline.set("timestamp_ns", args["arg0"].clone());
            deadline.set("kind", "minute-clock-deadline");
            let (first, second) = (self.row(deadline), self.row(row));
            self.requests.slot(slot).extend([first, second]);
        } else if let Some(family) = family(&kind) {
            let slot = request(family);
            let row = self.row(row);
            self.requests.slot(slot).push(row);
        }
    }
}

fn family(kind: &str) -> Option<&'static str> {
    if kind.starts_with("service:files-") {
        Some("files")
    } else if kind.starts_with("service:screenshot-") {
        Some("screenshot")
    } else if kind.starts_with("service:pipewire-")
        || matches!(
            kind,
            "service:portal-start" | "service:portal-picker-result"
        )
    {
        Some("pipewire")
    } else {
        None
    }
}

fn origin_kind(family_key: &str) -> &'static str {
    match family_key.split('\u{1f}').next().unwrap_or("") {
        "'files'" => "service:files-submit",
        "'pipewire'" => "service:portal-start",
        "'screenshot'" => "service:screenshot-queued",
        _ => "minute-clock-deadline",
    }
}

/// Python `analyze_services(records)`: `(stages, joins)`.
pub fn analyze(records: Vec<Value>) -> (Vec<Value>, Vec<Value>) {
    let mut index = Index {
        requests: Groups::new(),
        wire: Groups::new(),
        startup: Groups::new(),
        overlay: Groups::new(),
        visible: Groups::new(),
        wallpaper: Groups::new(),
        serial: 0,
    };

    let mut stages = Vec::new();

    for mut row in records {
        let kind = row["kind"].s().to_owned();
        let args = row["args"].clone();

        if kind == "surface-presented" && args["first_visible"] == Value::Bool(true) {
            let owner = [&args["owner_pid"], &args["owner_process_start_ticks"]];

            if owner.iter().all(|value| !value.is_null()) && !row["timestamp_ns"].is_null() {
                let slot = key(&owner);
                let visible = index.row(row.clone());
                index.visible.slot(slot).push(visible);
            }
        }

        if !kind.starts_with("service:")
            || ["pid", "process_start_ticks", "timestamp_ns"]
                .iter()
                .any(|field| row[*field].is_null())
        {
            continue;
        }

        if positive(&row["duration_ns"]) && positive(&args["arg3"]) {
            row.set("tid", args["arg3"].clone());
        }

        stages.push(row.clone());
        index.file(row);
    }

    (stages, joins(&index))
}

fn joins(index: &Index) -> Vec<Value> {
    let mut joins = Joins(Vec::new());

    for (slot, starts) in &index.startup.rows {
        if let (1, Some(first)) = (starts.len(), earliest(index.visible.get(slot))) {
            joins.connect(&starts[0].value, &first.value);
        }
    }

    for (slot, shows) in &index.overlay.rows {
        let Some(first) = earliest(index.visible.get(slot)) else {
            continue;
        };

        let preceding = shows
            .iter()
            .filter(|row| !latency(&row.value, &first.value).is_null());
        let last = preceding.fold(None, |best: Option<&Row>, row| match best {
            Some(current) if by_time(row, current) != Ordering::Greater => Some(current),
            _ => Some(row),
        });

        if let Some(last) = last {
            joins.connect(&last.value, &first.value);
        }
    }

    for (_, rows) in &index.wallpaper.rows {
        let mut sorted = rows.clone();
        // perf-ok: stable order matters (ties keep input order)
        sorted.sort_by(by_time);
        let mut parent: Option<&Row> = None;

        for row in &sorted {
            if row.value["kind"].s() == "service:wallpaper-prepare" {
                parent = Some(row);
            } else if let Some(parent) =
                parent.filter(|parent| parent.value.as_dict().is_some_and(|dict| !dict.is_empty()))
            {
                let end = num::add(time(parent), &parent.value["duration_ns"]);

                if num::cmp(time(row), &end).is_lt() {
                    joins.connect(&parent.value, &row.value);
                }
            }
        }
    }

    for (_, rows) in &index.wire.rows {
        if rows.len() == 2 {
            let mut sorted = rows.clone();
            // perf-ok: stable order matters (ties keep input order)
            sorted.sort_by(by_time);
            let (origin, target) = (&sorted[0].value, &sorted[1].value);

            if origin["kind"].s() == "service:capture-ready"
                && target["kind"].s() == "service:portal-frame-ready"
            {
                joins.connect(origin, target);
            }
        }
    }

    for (slot, rows) in &index.requests.rows {
        let wanted = origin_kind(slot);
        let starts: Vec<&Row> = rows
            .iter()
            .filter(|row| row.value["kind"].s() == wanted)
            .collect();

        if let [start] = starts.as_slice() {
            for row in rows.iter().filter(|row| row.serial != start.serial) {
                joins.connect(&start.value, &row.value);
            }
        }
    }

    joins.0
}
