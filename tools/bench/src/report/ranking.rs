//! Desktop cost ranking from bench JSON and the usage profile (port of cost_ranking.py).

use super::ranking_cost::{CONTINUOUS, CostUnit, cost_unit, general, override_flags};
use super::ranking_input::{
    EFFECT_ROWS, RunKey, SCALED_ROWS, Usage, competitors, expected_matrix, group_runs, median,
    profile, read, truthy,
};

use super::ranking_text::report_header;
use crate::common::json::Json;
use crate::common::{Result, repo};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const NO_VALUE: &str = "—";

type Best = BTreeMap<(String, String), (f64, String)>;
type Runs<'a> = BTreeMap<i64, &'a Json>;

/// Table row; sorts by priority, then by descending weighted impact.
struct Ranked {
    priority: u8,
    negative_weight: f64,
    cells: Vec<String>,
}

fn competitor_cells(
    data: &Json,
    best: &Best,
    cell: &RunKey,
    p50: f64,
    unit: &CostUnit,
) -> [String; 2] {
    let plain = cell.effects == "off" && cell.hdr == "off" && !truthy(data.get("content"));
    let comparison = plain
        .then(|| best.get(&(cell.operation.clone(), cell.size.clone())))
        .flatten();
    let Some((value, case)) = comparison else {
        return ["n/a".into(), "n/a".into()];
    };

    let has_content = data.fields().iter().any(|(k, _)| k == "content");

    let beats = if !has_content {
        "n/a"
    } else if p50 * unit.factor < *value {
        "yes"
    } else {
        "no"
    };

    [format!("{case} {value:.4} {}", unit.unit), beats.into()]
}

fn percentile(runs: &Runs, name: &str) -> Result<Vec<f64>> {
    runs.values()
        .map(|run| {
            run.get(name)
                .as_f64()
                .ok_or_else(|| format!("row lacks {name}"))
        })
        .collect()
}

/// Table row of one matrix cell from its three runs.
fn ranked_row(
    data: &Json,
    best: &Best,
    usage: &BTreeMap<String, Usage>,
    cell: &RunKey,
    runs: &Runs,
    suffix: &str,
) -> Result<Ranked> {
    let RunKey {
        operation,
        size,
        effects: mode,
        hdr,
    } = cell;

    if runs.keys().copied().collect::<Vec<_>>() != [1, 2, 3] {
        return Err(format!(
            "incomplete runs: {operation}, {size}, {mode}, HDR {hdr}"
        ));
    }

    let alias =
        if SCALED_ROWS.contains(&operation.as_str()) || operation == "Client commit/frame (PQ)" {
            "Client commit/frame"
        } else if operation == "Layout change (new content)" {
            "Layout change"
        } else {
            operation
        };
    let Usage { rate, owner } = usage
        .get(alias)
        .ok_or_else(|| format!("no usage row: {alias}"))?;
    let [p50, p95, p99] =
        ["p50", "p95", "p99"].map(|name| percentile(runs, name).map(|v| median(&v)));
    let (p50, p95, p99) = (p50?, p95?, p99?);
    let tails = percentile(runs, "p99")?;
    let spread = tails.iter().copied().fold(f64::MIN, f64::max)
        - tails.iter().copied().fold(f64::MAX, f64::min);
    let mut flags = override_flags(operation, alias, p99);
    let unit = cost_unit(operation, p50, *rate, !flags.is_empty());

    if CONTINUOUS.contains(&operation.as_str()) {
        flags.push("continuous");
    }

    let scaled = |x: f64| format!("{:.4}", x * unit.factor);
    let mut cold = NO_VALUE.to_owned();

    if EFFECT_ROWS.contains(&operation.as_str()) {
        let worst = percentile(runs, "cold_max")?
            .into_iter()
            .fold(f64::MIN, f64::max);
        cold = scaled(worst);
    }

    let color = if hdr == "on" { " · HDR on" } else { "" };

    let flag_text = if flags.is_empty() {
        NO_VALUE.to_owned()
    } else {
        flags.join(", ")
    };
    let mut cells = vec![
        format!("{operation} · {size} · {mode}{color}{suffix}"),
        format!("{} {}", scaled(p50), unit.unit),
        scaled(p95),
        scaled(p99),
        general(*rate),
        format!("{:.5} {}", unit.weight, unit.impact_unit),
        flag_text,
        owner.clone(),
        scaled(spread),
        cold,
    ];
    cells.extend(competitor_cells(data, best, cell, p50, &unit));

    Ok(Ranked {
        priority: unit.priority,
        negative_weight: -unit.weight,
        cells,
    })
}

/// Render the cost ranking markdown; fails when the run matrix is incomplete.
fn generate(
    data: &Json,
    usage: &BTreeMap<String, Usage>,
    label: &str,
    source: &str,
    competitor: Option<(&Path, &str)>,
) -> Result<String> {
    let best = competitor.map_or(Ok(BTreeMap::new()), |(_, text)| competitors(text))?;
    let groups = group_runs(data.get("desktop").items())?;
    let expected = expected_matrix(data, usage, &groups);
    let found: Vec<&RunKey> = groups.keys().collect();

    if found != expected.iter().collect::<Vec<_>>() {
        let missing: Vec<_> = expected
            .iter()
            .filter(|k| !groups.contains_key(*k))
            .collect();
        let extra: Vec<_> = found.iter().filter(|k| !expected.contains(**k)).collect();

        return Err(format!(
            "incomplete matrix: missing {missing:?}, unexpected {extra:?}"
        ));
    }

    let mut tags: Vec<&str> = data
        .get("content")
        .fields()
        .iter()
        .filter_map(|(_, value)| value.as_str())
        .filter(|value| value.starts_with("synthetic-"))
        .collect();
    tags.sort_unstable();

    let suffix = if tags.is_empty() {
        String::new()
    } else {
        format!(" · {}", tags.join(", "))
    };
    let mut rows = Vec::new();

    for (cell, runs) in &groups {
        rows.push(ranked_row(data, &best, usage, cell, runs, &suffix)?);
    }

    rows.sort_by(|a, b| {
        a.priority
            .cmp(&b.priority)
            .then(a.negative_weight.total_cmp(&b.negative_weight))
            .then_with(|| a.cells.cmp(&b.cells))
    });
    let mut lines = report_header(label, source, competitor.map(|(path, _)| path));
    lines.extend(
        rows.iter()
            .map(|row| format!("| {} |", row.cells.join(" | "))),
    );

    Ok(lines.join("\n") + "\n")
}

/// Latest saved competitor comparison, `????-??-??-competitors.json`.
fn latest_competitors(directory: &Path) -> Option<PathBuf> {
    let dated = |name: &str| {
        let bytes = name.as_bytes();
        name.ends_with("-competitors.json")
            && bytes.len() == 27
            && bytes[..10].iter().enumerate().all(|(at, b)| match at {
                4 | 7 => *b == b'-',
                _ => b.is_ascii_digit(),
            })
    };

    fs::read_dir(directory)
        .ok()?
        .flatten()
        .filter(|entry| dated(&entry.file_name().to_string_lossy()))
        .map(|entry| entry.path())
        .max()
}

/// Write the cost ranking of a bench result file.
pub fn write_cost_ranking(
    machine_json: &Path,
    output: &Path,
    label: &str,
    competitors: bool,
) -> Result<()> {
    let root = repo::root();
    let usage = profile(&read(&root.join("docs/architecture/benchmark-weights.md"))?)?;
    let latest = competitors
        .then(|| latest_competitors(&root.join("docs/performance/benchmarks")))
        .flatten();
    let saved = latest
        .as_deref()
        .map(|path| read(path).map(|text| (path, text)))
        .transpose()?;
    let data = Json::parse(&read(machine_json)?)?;
    let source = machine_json
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let page = generate(
        &data,
        &usage,
        label,
        &source,
        saved.as_ref().map(|(p, t)| (*p, t.as_str())),
    )?;

    if let Some(parent) = output.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }

    let staged = output.with_extension("tmp");
    fs::write(&staged, page).map_err(|e| format!("{}: {e}", staged.display()))?;
    fs::rename(&staged, output).map_err(|e| format!("{}: {e}", output.display()))
}
