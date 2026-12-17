//! Entries no [`super::collect`] spec shape covers, and the owning file of any derived item.

use super::Row;
use super::collect::{Ctx, text};
use super::owner::Repo;
use crate::common::json::Json;

const NAMES: [&str; 22] = [
    "name",
    "path",
    "label",
    "class",
    "source",
    "stage",
    "category",
    "thread",
    "app_id",
    "driver",
    "reason",
    "key",
    "detail",
    "client",
    "surface",
    "window",
    "route",
    "span",
    "component",
    "function",
    "pass",
    "job",
];
const COSTS: [&str; 10] = [
    "peak",
    "total",
    "bytes",
    "pss_kib",
    "rss_kib",
    "per_s",
    "cpu_percent",
    "count",
    "last",
    "value",
];
/// Numbers that identify or time-stamp an item rather than cost anything.
const IDENTITY: [&str; 9] = [
    "pid",
    "tid",
    "line",
    "surface_id",
    "id",
    "started",
    "hz",
    "rank",
    "samples",
];

/// An analyzer item no [`super::collect`] shape covers still is an entry: a volume row (score 0, `[agg]`)
/// that names its first text field and shows its main number. Containers with nested lists are
/// walked instead.
pub(super) fn listed(
    item: &Json,
    path: &str,
    process: &str,
    ctx: &Ctx,
    out: &mut Vec<Row>,
) -> bool {
    let Json::Obj(fields) = item else {
        return false;
    };
    if fields.iter().any(|(_, v)| matches!(v, Json::Arr(_))) {
        return false;
    }
    let number = |key: &str| item.get(key).as_f64();
    let cost = COSTS
        .iter()
        .find_map(|k| number(k).map(|v| (*k, v)))
        .or_else(|| {
            fields.iter().find_map(|(k, v)| {
                let skip = IDENTITY.contains(&k.as_str())
                    || k.ends_with("_ns")
                    || k.ends_with("_at")
                    || k.ends_with("_ticks");
                v.as_f64().filter(|_| !skip).map(|v| (k.as_str(), v))
            })
        });
    let (Some(name), Some((field, value))) = (text(item, &NAMES), cost) else {
        return false;
    };
    let bare = name.clone();
    let name = match item.get("pid").as_f64() {
        Some(pid) => format!("{name} ({pid:.0})"),
        None => name,
    };
    let Some(area) = stilra_score::area("cpu") else {
        return false;
    };
    let here = text(item, &["file", "location"]).unwrap_or_default();
    let here = if here.is_empty() || here == "?" {
        bare
    } else {
        here
    };
    let kind = path.rsplit('.').find(|s| !s.is_empty()).unwrap_or("item");
    let mut row = Row::new(
        "item",
        area,
        format!("{kind}: {name}"),
        ctx.repo.map(&here, process),
        process.to_owned(),
        format!("{field} {value}"),
    );
    row.weight = 0.0;
    row.agg = true;
    out.push(row);
    true
}

/// File of a derived item: its `file`/`location`, a span's first `entries` path, a frame inside
/// the process's own binary, else its subsystem or source.
pub(super) fn item_owner(item: &Json, name: &str, process: &str, repo: &Repo) -> String {
    let named = |keys: &[&str]| {
        keys.iter()
            .filter_map(|k| item.get(k).as_str())
            .find(|t| !t.is_empty() && *t != "?")
            .map(str::to_owned)
    };
    let entry = item.get("entries").items().iter().find_map(|e| {
        e.as_str()
            .map(|e| e.split("::").next().unwrap_or(e).to_owned())
    });
    if let Some(file) = named(&["file", "location"]).or(entry) {
        return repo.map(&file, process);
    }
    let own = repo.map(name, process);
    if !own.starts_with("external") {
        return own;
    }
    named(&["subsystem", "source"]).map_or(own, |detail| repo.map(&detail, process))
}
