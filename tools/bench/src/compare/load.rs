//! Load a saved Stage 2 report into rows of repeat metrics (port of bench_compare.load).

use crate::common::Result;
use crate::common::json::Json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub const LATENCY: [&str; 4] = ["p50", "p95", "p99", "max"];
const RESOURCE_METRICS: [&str; 5] = ["cpu_ns", "rss_kib", "pss_kib", "wakeups", "gpu_ns"];
const MINIMAL_RESOURCE_AREAS: [&str; 7] = [
    "idle",
    "files",
    "panel",
    "swipe",
    "churn",
    "energy",
    "energy-idle",
];
const SHARED_COMPONENT_WINDOW: [&str; 3] = [
    "Editor configure to commit",
    "Editor save to publish",
    "Power menu hide",
];
/// Samples per cold start, per thumbnail decode row and the churn cycle cap of the suite.
pub const STARTUP_SAMPLES: usize = 4;
const THUMBNAIL_COUNT: usize = 48;
const MAX_CYCLES: usize = 8;

/// `operation / size / renderer / effects`, or the single `wm executable` entry.
pub type Key = Vec<String>;
/// Metric name to value in report order; `None` is a JSON null.
pub type Metrics = Vec<(String, Option<f64>)>;

pub struct Loaded {
    pub report: Json,
    pub rows: BTreeMap<Key, BTreeMap<usize, Metrics>>,
    pub areas: BTreeMap<Key, String>,
}

/// Area of rows in saved reports that predate explicit area metadata.
fn row_area(operation: &str, effects: &str) -> &'static str {
    let lower = operation.to_lowercase();

    if lower.contains("game") {
        return "game";
    }

    if operation.starts_with("Idle ") {
        return "idle";
    }

    if operation.starts_with("Swipe ") {
        return "swipe";
    }

    if operation.starts_with("DMA-BUF") {
        return "compose";
    }

    if lower.contains("resize") {
        return "resize";
    }

    match operation {
        "Idle" => "idle",
        "Key press" | "Pointer motion" => "input",
        "Cold first frame" => "startup",
        "Output share copy" => "capture",
        "ICC commit/frame"
        | "ICC CPU/frame"
        | "HDR ICC commit/frame"
        | "HDR ICC CPU/frame"
        | "Night light commit/frame"
        | "Night light CPU/frame"
        | "Uncorrected commit/frame"
        | "Uncorrected CPU/frame" => "color",
        _ if effects == "on" => "effects",
        _ => "compose",
    }
}

fn text<'a>(row: &'a Json, name: &str) -> Result<&'a str> {
    row.get(name)
        .as_str()
        .ok_or_else(|| format!("missing {name:?}"))
}

fn has(row: &Json, name: &str) -> bool {
    row.fields().iter().any(|(key, _)| key == name)
}

/// A metric member: `None` for JSON null, an error when absent.
fn member(row: &Json, name: &str) -> Result<Option<f64>> {
    if !has(row, name) {
        return Err(format!("missing {name:?}"));
    }

    Ok(row.get(name).as_f64())
}

fn count_field(report: &Json, name: &str) -> Result<usize> {
    report
        .get(name)
        .as_f64()
        .map(|n| n as usize)
        .ok_or_else(|| format!("missing {name:?}"))
}

fn set(metrics: &mut Metrics, name: &str, value: Option<f64>) {
    match metrics.iter_mut().find(|(key, _)| key == name) {
        Some(slot) => slot.1 = value,
        None => metrics.push((name.to_owned(), value)),
    }
}

fn drop_metric(metrics: &mut Metrics, name: &str) -> Result<()> {
    let before = metrics.len();
    metrics.retain(|(key, _)| key != name);

    (metrics.len() < before)
        .then_some(())
        .ok_or_else(|| format!("missing {name:?}"))
}

fn latency_metrics(latency: &Json) -> Result<Metrics> {
    LATENCY
        .iter()
        .map(|name| Ok(((*name).to_owned(), member(latency, name)?)))
        .collect()
}

struct Shape<'a> {
    row: &'a Json,
    operation: &'a str,
    renderer: &'a str,
    area: &'a str,
    schema: usize,
    expanded: bool,
}

/// The metrics one row contributes, by the same precedence as the Python chain.
fn shape(context: &Shape, latency: &Json) -> Result<Metrics> {
    let (row, operation, area) = (context.row, context.operation, context.area);
    let mut metrics = Metrics::new();

    if latency != &Json::Null {
        metrics = latency_metrics(latency)?;
    }

    if area != "startup" {
        for name in RESOURCE_METRICS {
            set(&mut metrics, name, member(row, name)?);
        }
    }

    let p50 = latency.get("p50").as_f64().ok_or("row has no latency");

    if area == "components" && context.renderer == "client" {
        // Standalone kernel subprocesses have no compositor or GPU window.
        metrics.retain(|(name, _)| LATENCY.contains(&name.as_str()) || name == "cpu_ns");
    } else if operation.ends_with("CPU/frame") {
        metrics = vec![("cpu_ns_per_frame".into(), Some(p50?))];
    } else if operation.ends_with("CPU/event") {
        metrics.retain(|(name, _)| !LATENCY.contains(&name.as_str()));
        set(&mut metrics, "cpu_ns_per_event", Some(p50?));
    } else if SHARED_COMPONENT_WINDOW.contains(&operation) {
        metrics = latency_metrics(latency)?;
    } else if area == "xwayland" {
        // The CPU/event row owns the mixed run's shared resource window.
        if !["Xwayland idle", "Xwayland Vulkan XCB frame interval"].contains(&operation) {
            metrics = latency_metrics(latency)?;
        }
    } else if area == "multimonitor" {
        if operation != "WM-1 cadence with WM-2 idle" {
            for name in RESOURCE_METRICS {
                drop_metric(&mut metrics, name)?;
            }
        }
    } else if context.schema == 2
        && !context.expanded
        && operation != "Idle"
        && !MINIMAL_RESOURCE_AREAS.contains(&area)
        && area != "startup"
    {
        for name in ["cpu_ns", "rss_kib", "pss_kib", "wakeups"] {
            drop_metric(&mut metrics, name)?;
        }
    }

    if has(row, "cpu_ns_per_frame") {
        set(
            &mut metrics,
            "cpu_ns_per_frame",
            member(row, "cpu_ns_per_frame")?,
        );
        drop_metric(&mut metrics, "cpu_ns")?;
    }

    if has(row, "missed") {
        set(&mut metrics, "missed", member(row, "missed")?);
    }

    Ok(metrics)
}

fn sample_count(operation: &str, area: &str, samples: usize) -> usize {
    if operation == "Cold first frame" {
        STARTUP_SAMPLES
    } else if operation.starts_with("Files thumbnail decode (") {
        THUMBNAIL_COUNT
    } else if operation.ends_with("CPU/frame")
        || operation.ends_with("CPU/event")
        || operation == "Xwayland cold connect/frame"
    {
        1
    } else if area == "churn" {
        samples.min(MAX_CYCLES)
    } else {
        samples
    }
}

pub fn load(path: &Path) -> Result<Loaded> {
    let text_of = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let report = Json::parse(&text_of)?;
    let schema = count_field(&report, "schema")?;
    let repeats = count_field(&report, "repeats")?;
    let samples = count_field(&report, "samples")?;

    let minimum = match schema {
        1 => Some(1000),
        2 => Some(8),
        _ => None,
    };

    let startup_pairs = schema == 2
        && repeats >= 8
        && samples >= 1
        && report
            .get("rows")
            .items()
            .iter()
            .all(|r| r.get("area").as_str() == Some("startup"));

    if !startup_pairs && (minimum.is_none_or(|m| samples < m) || repeats < 3) {
        return Err(format!("{}: need a full Stage 2 run", path.display()));
    }

    let expected: BTreeSet<usize> = (1..=repeats).collect();
    let mut rows: BTreeMap<Key, BTreeMap<usize, Metrics>> = BTreeMap::new();
    let mut areas = BTreeMap::new();
    let expanded = report.get("expanded").as_bool().unwrap_or(false);

    for row in report.get("rows").items() {
        let (operation, effects) = (text(row, "operation")?, text(row, "effects")?);
        let key: Key = ["operation", "size", "renderer", "effects"]
            .iter()
            .map(|name| text(row, name).map(str::to_owned))
            .collect::<Result<_>>()?;
        let run = row.get("run").as_f64().ok_or("missing \"run\"")? as usize;
        let latency = row.get("latency_ns");
        let idle =
            operation == "Idle" || operation == "Xwayland idle" || operation.starts_with("Idle ");
        let energy = row.get("area").as_str() == Some("energy");

        if rows.get(&key).is_some_and(|r| r.contains_key(&run))
            || (latency == &Json::Null) != (idle || energy)
        {
            return Err(format!(
                "{}: invalid repeat {run} for {key:?}",
                path.display()
            ));
        }

        let area = row
            .get("area")
            .as_str()
            .unwrap_or_else(|| row_area(operation, effects));
        areas.insert(key.clone(), area.to_owned());

        if latency != &Json::Null
            && count_field(latency, "n")? != sample_count(operation, area, samples)
        {
            return Err(format!(
                "{}: wrong sample count for {key:?}",
                path.display()
            ));
        }

        let context = Shape {
            row,
            operation,
            renderer: &key[2],
            area,
            schema,
            expanded,
        };

        let metrics = shape(&context, latency)?;
        rows.entry(key).or_default().insert(run, metrics);
    }

    if rows.is_empty()
        || rows
            .values()
            .any(|runs| !runs.keys().copied().eq(expected.iter().copied()))
    {
        return Err(format!("{}: incomplete repeats", path.display()));
    }

    if let Some(bytes) = report.get("binary_bytes").as_f64() {
        let metrics = vec![("binary_bytes".to_owned(), Some(bytes))];
        rows.insert(vec!["wm executable".into()], BTreeMap::from([(1, metrics)]));
    }

    Ok(Loaded {
        report,
        rows,
        areas,
    })
}
