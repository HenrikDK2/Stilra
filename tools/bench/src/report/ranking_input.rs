//! Inputs of the cost ranking: usage profile, saved competitor runs and the run matrix.

use crate::common::Result;
use crate::common::json::Json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub const EFFECT_ROWS: [&str; 2] = ["Effects redraw", "Effects wallpaper fade"];
pub const STOCK_DRAG: &str = "Output-sized stock drag";
pub const HDR_ROWS: [&str; 3] = [
    "Client commit/frame",
    "Client commit/frame (PQ)",
    "CPU under 120 Hz client",
];
pub const SCALED_ROWS: [&str; 2] = [
    "Client commit/frame (scale 1.5)",
    "Client commit/host frame (nested scale 1.5)",
];
pub const SIZES: [&str; 2] = ["1920x1080", "5120x1440"];
pub const FIXED_EFFECTS_MODE: &str = "75%/24/20%";
pub const LAYOUT_NEW_CONTENT: &str = "Layout change (new content)";
pub const CPU_OPERATION: &str = "CPU under 120 Hz client";
pub const WAKEUP_OPERATION: &str = "Idle wakeups";
pub const PSS_OPERATION: &str = "PSS";

/// How often an operation happens and which module owns it.
pub struct Usage {
    pub rate: f64,
    pub owner: String,
}

/// One matrix cell: operation, output size, effects mode and HDR state.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct RunKey {
    pub operation: String,
    pub size: String,
    pub effects: String,
    pub hdr: String,
}

fn key(operation: &str, size: &str, effects: &str, hdr: &str) -> RunKey {
    RunKey {
        operation: operation.into(),
        size: size.into(),
        effects: effects.into(),
        hdr: hdr.into(),
    }
}

/// Parse the usage profile table into operation -> usage.
pub fn profile(text: &str) -> Result<BTreeMap<String, Usage>> {
    let mut result = BTreeMap::new();

    for line in text.lines().filter(|l| l.starts_with('|')) {
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        let [operation, rate, _, owner] = cells[..] else {
            return Err(format!("usage profile row: {line}"));
        };

        if operation != "Operation" && operation != "---" {
            let rate = rate.parse().map_err(|_| format!("usage rate: {line}"))?;
            let owner = owner.to_owned();
            result.insert(operation.to_owned(), Usage { rate, owner });
        }
    }

    Ok(result)
}

fn number(row: &Json, name: &str) -> Result<f64> {
    row.get(name)
        .as_f64()
        .ok_or_else(|| format!("missing number {name}"))
}

/// Metrics one competitor run reports, keyed by operation name.
fn competitor_metrics(row: &Json) -> Result<Vec<(&'static str, f64)>> {
    let mut metrics = vec![(PSS_OPERATION, number(row, "mapped")? / 1024.0)];

    if let Some(wake) = row.get("mapped_wake").as_f64() {
        metrics.push((WAKEUP_OPERATION, wake));
    }

    if let Some(first) = row.get("key").items().first() {
        metrics.push(("Key press", first.as_f64().ok_or("key sample")?));
    }

    // Sway requests the same 120 Hz output mode as the desktop CPU workload.
    if row
        .get("case")
        .as_str()
        .is_some_and(|c| c.starts_with("sway-"))
    {
        metrics.push((CPU_OPERATION, number(row, "cpu")?));
    }

    Ok(metrics)
}

/// Median as Python's `statistics.median`.
pub fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;

    if sorted.len() % 2 == 1 {
        sorted[middle]
    } else {
        (sorted[middle - 1] + sorted[middle]) / 2.0
    }
}

/// Best competitor median per (operation, size) as (median, case).
pub fn competitors(text: &str) -> Result<BTreeMap<(String, String), (f64, String)>> {
    let mut samples: BTreeMap<(String, String, String), Vec<f64>> = BTreeMap::new();

    for row in Json::parse(text)?.get("runs").items() {
        let case = row.get("case").as_str().ok_or("competitor case")?;
        let failed = row.fields().iter().any(|(name, _)| name == "error");

        if case == "wm" || failed {
            continue;
        }

        let size = row.get("size").as_str().ok_or("competitor size")?;

        for (operation, value) in competitor_metrics(row)? {
            let id = (operation.to_owned(), size.to_owned(), case.to_owned());
            samples.entry(id).or_default().push(value);
        }
    }

    let mut best: BTreeMap<(String, String), (f64, String)> = BTreeMap::new();

    for ((operation, size, case), values) in samples {
        let candidate = (median(&values), case);
        let slot = best
            .entry((operation, size))
            .or_insert_with(|| candidate.clone());

        if candidate
            .partial_cmp(slot)
            .is_some_and(|order| order.is_lt())
        {
            *slot = candidate;
        }
    }

    Ok(best)
}

/// Group desktop rows by matrix cell, then by run number.
pub fn group_runs(rows: &[Json]) -> Result<BTreeMap<RunKey, BTreeMap<i64, &Json>>> {
    let mut groups: BTreeMap<RunKey, BTreeMap<i64, &Json>> = BTreeMap::new();

    for row in rows {
        let text = |name: &str| row.get(name).as_str().ok_or(format!("row field {name}"));
        let hdr = row.get("hdr").as_str().unwrap_or("off");
        let cell = key(text("operation")?, text("size")?, text("effects")?, hdr);
        let run = number(row, "run")? as i64;
        let runs = groups.entry(cell).or_default();

        if runs.contains_key(&run) || number(row, "n")? < 1.0 {
            return Err(format!("duplicate or empty run: {}", row.write()));
        }

        runs.insert(run, row);
    }

    Ok(groups)
}

/// Python truthiness of a JSON value.
pub fn truthy(value: &Json) -> bool {
    match value {
        Json::Null => false,
        Json::Bool(flag) => *flag,
        Json::Num(number) => *number != 0.0,
        Json::Str(text) => !text.is_empty(),
        Json::Arr(items) => !items.is_empty(),
        Json::Obj(fields) => !fields.is_empty(),
    }
}

/// Every matrix cell a complete report must contain.
pub fn expected_matrix(
    data: &Json,
    usage: &BTreeMap<String, Usage>,
    groups: &BTreeMap<RunKey, BTreeMap<i64, &Json>>,
) -> BTreeSet<RunKey> {
    let mut expected = BTreeSet::new();
    let standard = usage
        .keys()
        .filter(|name| !EFFECT_ROWS.contains(&name.as_str()) && name.as_str() != STOCK_DRAG);

    for operation in standard {
        for size in SIZES {
            for mode in ["on", "off"] {
                expected.insert(key(operation, size, mode, "off"));
            }
        }
    }

    for operation in EFFECT_ROWS {
        for size in SIZES {
            expected.insert(key(operation, size, FIXED_EFFECTS_MODE, "off"));
        }
    }

    let has = |name: &str| data.fields().iter().any(|(k, _)| k == name);
    let scaled = truthy(data.get("desktop_scaled"))
        || groups
            .keys()
            .any(|k| SCALED_ROWS.contains(&k.operation.as_str()));
    let mut both = Vec::new();

    if has("content") {
        both.push(LAYOUT_NEW_CONTENT);
    }

    if scaled {
        both.extend(SCALED_ROWS);
    }

    for operation in both {
        for size in SIZES {
            for mode in ["on", "off"] {
                expected.insert(key(operation, size, mode, "off"));
            }
        }
    }

    expected.insert(key(STOCK_DRAG, "5120x1440", "off", "off"));

    // Historical reports predate the optional HDR matrix.
    if truthy(data.get("desktop_hdr")) || groups.keys().any(|k| k.hdr == "on") {
        for operation in HDR_ROWS {
            for size in SIZES {
                expected.insert(key(operation, size, "off", "on"));
            }
        }
    }

    expected
}

pub fn read(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_follows_python() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), 2.5);
    }

    #[test]
    fn profile_skips_header_rows() {
        let text = "intro\n| Operation | Frequency/h | Basis | Owner module |\n\
            | --- | ---: | --- | --- |\n| PSS | 3600 | resident | compositor |\n";
        let usage = profile(text).unwrap();

        assert_eq!(usage.len(), 1);
        assert_eq!(usage["PSS"].rate, 3600.0);
        assert_eq!(usage["PSS"].owner, "compositor");
    }

    #[test]
    fn competitors_pick_lowest_median() {
        let text = r#"{"runs":[
            {"case":"wm","size":"s","mapped":1,"key":[],"cpu":0},
            {"case":"a","size":"s","mapped":2048,"key":[5],"cpu":0},
            {"case":"b","size":"s","mapped":1024,"key":[],"cpu":0,"mapped_wake":7},
            {"case":"c","size":"s","mapped":1,"key":[],"cpu":0,"error":"x"}]}"#;
        let best = competitors(text).unwrap();

        assert_eq!(best[&("PSS".to_owned(), "s".to_owned())], (1.0, "b".into()));
        assert_eq!(best[&("Key press".into(), "s".into())], (5.0, "a".into()));
        assert_eq!(
            best[&("Idle wakeups".into(), "s".into())],
            (7.0, "b".into())
        );
    }
}
