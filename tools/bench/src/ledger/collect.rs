//! Ledger rows of one capture: the `scores.json` gauges plus every analyzer array of `report.json`.

use super::items::{item_owner, listed};
use super::owner::Repo;
use super::{Row, wm_rss_mib};
use crate::common::Result;
use crate::common::json::Json;
use std::path::{Path, PathBuf};

/// One analyzer array shape of `report.json`, matched on its field names.
struct Spec {
    kind: &'static str,
    area: &'static str,
    name: &'static [&'static str],
    cost: &'static str,
    /// Divides the field into the unit shown.
    per: f64,
    unit: &'static str,
    /// Overlapping view of work another array already lists.
    agg: bool,
}

const fn spec(
    kind: &'static str,
    area: &'static str,
    name: &'static [&'static str],
    cost: &'static str,
) -> Spec {
    Spec {
        kind,
        area,
        name,
        cost,
        per: 1.0,
        unit: "",
        agg: false,
    }
}

const SPECS: &[Spec] = &[
    Spec {
        unit: "s self",
        ..spec("function", "cpu", &["function"], "self_cpu_s")
    },
    Spec {
        per: 1e9,
        unit: "s self",
        agg: true,
        ..spec("span", "cpu", &["span"], "self_ns")
    },
    Spec {
        per: 1024.0,
        unit: "KiB live",
        ..spec("alloc", "ram", &["function"], "live_bytes")
    },
    Spec {
        unit: "wakeups/s",
        ..spec("wakeup", "idle", &["source", "name"], "per_s")
    },
    Spec {
        per: 1e6,
        unit: "ms gpu",
        ..spec("gpu-pass", "gpu", &["pass", "job"], "gpu_ns")
    },
    Spec {
        per: 1.0,
        unit: "ms p95",
        ..spec("stage", "latency", &["stage"], "p95_ms")
    },
];

/// Capture directory: a directory with `scores.json`, or a ZIP unpacked to a scratch directory.
pub struct Capture {
    _scratch: Option<crate::fixture_io::Scratch>,
    scores: Json,
    pub report: Json,
}

fn find(root: &Path, depth: u32) -> Option<PathBuf> {
    if root.join("scores.json").is_file() || root.join("capture.json").is_file() {
        return Some(root.to_owned());
    }
    let dirs = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir());
    dirs.filter(|_| depth > 0)
        .find_map(|dir| find(&dir, depth - 1))
}

pub fn open(path: &str) -> Result<Capture> {
    let path = Path::new(path);
    let (root, scratch) = if path.is_dir() {
        (path.to_owned(), None)
    } else {
        let tmp =
            crate::fixture_io::Scratch::new("stilra-ledger-").map_err(|error| error.to_string())?;
        let target = tmp.path().to_string_lossy().into_owned();
        let zip = path.to_string_lossy().into_owned();
        let out = crate::common::process::capture("unzip", &["-q", "-o", &zip, "-d", &target])?;
        if !out.status.success() {
            return Err(format!(
                "unzip {zip}: {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        (tmp.path().to_owned(), Some(tmp))
    };
    let dir = find(&root, 3).ok_or_else(|| format!("{}: no capture directory", path.display()))?;
    let scores = read(&dir, "scores.json")?;
    let report = read(&dir, "report.json")?;
    validate(&scores, &report).map_err(|error| format!("{}: {error}", dir.display()))?;
    Ok(Capture {
        scores,
        report,
        _scratch: scratch,
    })
}

fn read(dir: &Path, name: &str) -> Result<Json> {
    let path = dir.join(name);
    let text = std::fs::read_to_string(&path).map_err(|error| {
        format!(
            "{}: {error}; run stilra-profile report first",
            path.display()
        )
    })?;
    Json::parse(&text).map_err(|error| format!("{}: {error}", path.display()))
}

fn validate(scores: &Json, report: &Json) -> Result<()> {
    let Json::Arr(rows) = scores.get("rows") else {
        return Err("scores.json has no rows array".into());
    };
    if !matches!(report, Json::Obj(_)) {
        return Err("report.json must contain an object".into());
    }

    for (index, row) in rows.iter().enumerate() {
        let valid_series = |key| match row.get(key) {
            Json::Arr(values) if !values.is_empty() => values.iter().all(|value| {
                matches!(value, Json::Null) || value.as_f64().is_some_and(f64::is_finite)
            }),
            _ => false,
        };

        if row.get("area").as_str().is_none()
            || row.get("key").as_str().is_none()
            || !valid_series("values")
            || !valid_series("scores")
            || row.get("values").items().len() != row.get("scores").items().len()
        {
            return Err(format!("scores.json row {} is malformed", index + 1));
        }
    }
    Ok(())
}

pub(super) fn text(item: &Json, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|k| item.get(k).as_str())
        .map(str::to_owned)
}

/// Process column and owner of a scored gauge row. `label` is `name (pid)` for process rows;
/// profiler and snapshot gauges are stilra-wm's own, and a Stilra binary owns its package.
fn gauge_owner(key: &str, label: &str, repo: &Repo) -> (String, String) {
    let (name, pid) = label.split_once(" (").map_or((label, ""), |(n, p)| (n, p));
    let own = key.starts_with("profiler:") || key.starts_with("snapshot:");
    let shown = if stilra_score::is_wm(name) {
        "wm"
    } else {
        stilra_score::binary(name)
    };
    let process = if pid.is_empty() {
        shown.to_owned()
    } else {
        format!("{shown} ({pid}")
    };
    let package = if own || key.contains(".wm.") {
        repo.process_package("wm")
    } else {
        repo.process_package(name)
    };
    let file = package.unwrap_or_else(|| format!("external: client ({shown})"));
    (process, file)
}

fn gauge_rows(scores: &Json, repo: &Repo, out: &mut Vec<Row>) {
    for row in scores.get("rows").items() {
        let (Some(area_id), Some(key)) = (row.get("area").as_str(), row.get("key").as_str()) else {
            continue;
        };
        let Some(area) = stilra_score::area(area_id) else {
            continue;
        };
        let value = row.get("values").items().first().and_then(Json::as_f64);
        let score = row.get("scores").items().first().and_then(Json::as_f64);
        let (Some(value), Some(score)) = (value, score) else {
            continue;
        };
        let label = row.get("label").as_str().unwrap_or("wm");
        let (process, file) = gauge_owner(key, label, repo);
        let entry = key.split_once(':').map_or(key, |(_, path)| path).to_owned();
        let cost = format!("{} {value:.3}", area.label);
        let mut row = Row::new("gauge", area, entry, file, process, cost);
        row.score = score;
        out.push(row);
    }
}

/// What `walk` knows besides the position: the repo index and the stilra-wm RSS for RAM weights.
pub(super) struct Ctx<'a> {
    pub(super) repo: &'a Repo,
    pub(super) wm: Option<f64>,
}

/// Process of a component or process field: `wm` for stilra-wm in any wrapped spelling.
fn process_of(name: &str) -> String {
    if stilra_score::is_wm(name) {
        "wm".to_owned()
    } else {
        stilra_score::binary(name).to_owned()
    }
}

fn walk(json: &Json, path: &str, process: &str, ctx: &Ctx, out: &mut Vec<Row>) {
    let own = text(json, &["component", "process"]).map(|name| process_of(&name));
    let process = own.as_deref().unwrap_or(process);
    match json {
        Json::Obj(fields) => {
            for (key, value) in fields {
                walk(value, &format!("{path}.{key}"), process, ctx, out);
            }
        }
        Json::Arr(items) => {
            for item in items {
                let hit = SPECS
                    .iter()
                    .find(|s| text(item, s.name).is_some() && item.get(s.cost).as_f64().is_some());
                match hit {
                    Some(s) => derived(s, item, path, process, ctx, out),
                    None if listed(item, path, process, ctx, out) => {}
                    None => walk(item, path, process, ctx, out),
                }
            }
        }
        _ => {}
    }
}

fn derived(spec: &Spec, item: &Json, path: &str, process: &str, ctx: &Ctx, out: &mut Vec<Row>) {
    let (Some(name), Some(value)) = (text(item, spec.name), item.get(spec.cost).as_f64()) else {
        return;
    };
    let Some(area) = stilra_score::area(spec.area) else {
        return;
    };
    let file = item_owner(item, &name, process, ctx.repo);
    let weight = stilra_score::weight(area, (process == "wm").then_some(ctx.wm).flatten());
    let mut row = Row::new(
        spec.kind,
        area,
        name,
        file,
        process.to_owned(),
        format!("{:.3} {}", value / spec.per, spec.unit),
    );
    row.raw = value / spec.per;
    row.weight = f64::from(weight);
    row.agg = spec.agg || path.contains("windows") || path.contains("hotspots");
    out.push(row);
}

/// Every row of the capture: scores first, then analyzer rows. Duplicates of a row seen earlier
/// are views of the same work and become `[agg]`; derived scores are weight × share of the kind.
pub fn rows(capture: &Capture, repo: &Repo) -> Vec<Row> {
    let mut out = Vec::new();
    gauge_rows(&capture.scores, repo, &mut out);
    let report = &capture.report;
    let ctx = Ctx {
        repo,
        wm: wm_rss_mib(report),
    };
    walk(report, "", "wm", &ctx, &mut out);
    // Repeats of one row are views of the same work: `[agg]`, each still a row of its own.
    let mut seen = std::collections::HashMap::<_, usize>::new();
    for row in &mut out {
        let key = (
            row.kind,
            row.entry.clone(),
            row.process.clone(),
            row.file.clone(),
        );
        let n = seen.entry(key).or_default();
        *n += 1;
        if *n > 1 {
            row.agg = true;
            row.entry = format!("{} #{n}", row.entry);
        }
    }
    let mut totals = std::collections::BTreeMap::<&str, f64>::new();
    for row in out.iter().filter(|r| r.kind != "gauge" && !r.agg) {
        *totals.entry(row.kind).or_default() += row.raw;
    }
    for row in out.iter_mut().filter(|r| r.kind != "gauge") {
        let total = totals.get(row.kind).copied().unwrap_or(0.0);
        row.score = if total > 0.0 {
            row.weight * row.raw / total
        } else {
            0.0
        };
    }
    out
}
