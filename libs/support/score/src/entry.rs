//! Scored entries of one or more captures: cost, weighted score, ranking and the two outputs
//! (`## Scores` markdown, `scores.json`).

use crate::{AREAS, classify, weight};
use std::cmp::Ordering;
use std::collections::BTreeMap;

/// One gauge reading of one capture.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub area: &'static str,
    pub key: String,
    /// What the reading belongs to: a process, client, phase or library.
    pub label: String,
    pub value: f64,
    /// A stable comparison label when the displayed one contains a process ID.
    pub peer: Option<String>,
    pub weight: u32,
    /// `value / reference`; for higher-is-better keys the shortfall against the reference.
    pub cost: f64,
}

impl Entry {
    /// `None` when no area scores `key`, or the value is not a finite number.
    /// `wm_rss_mib` is set for stilra-wm readings (see [`weight`]).
    pub fn new(key: &str, label: &str, value: f64, wm_rss_mib: Option<f64>) -> Option<Self> {
        let (area, def) = classify(key)?;
        if !value.is_finite() {
            return None;
        }
        let cost = if def.higher_is_better {
            (def.reference - value).max(0.0) / def.reference
        } else {
            value.max(0.0) / def.reference
        };
        Some(Self {
            area: area.id,
            key: key.to_owned(),
            label: label.to_owned(),
            value,
            peer: None,
            weight: weight(area, wm_rss_mib),
            cost,
        })
    }

    pub fn score(&self) -> f64 {
        f64::from(self.weight) * self.cost
    }
}

/// One entry across the captures: its value and weighted score in each (`None`: not measured).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub area: &'static str,
    pub key: String,
    pub label: String,
    pub weight: u32,
    pub weights: Vec<Option<u32>>,
    pub values: Vec<Option<f64>>,
    pub scores: Vec<Option<f64>>,
}

impl Row {
    /// The lower score of the captures, a missing one counting as zero, so only a cost both
    /// captures show ranks high.
    pub fn rank_score(&self) -> f64 {
        let each = self.scores.iter().map(|score| score.unwrap_or(0.0));
        each.fold(f64::INFINITY, f64::min)
    }

    fn best(&self) -> f64 {
        self.scores.iter().flatten().fold(0.0, |a, b| a.max(*b))
    }
}

/// Merge the entries of each capture into rows, ranked within every area, highest first. With two
/// captures the rank is the lower of the two scores; the ties and the single capture rank by the
/// higher one. No row is dropped.
pub fn rank(captures: &[Vec<Entry>]) -> Vec<Row> {
    let mut rows: BTreeMap<(usize, &str, &str), Row> = BTreeMap::new();
    for (index, entries) in captures.iter().enumerate() {
        for entry in entries {
            let at = AREAS
                .iter()
                .position(|a| a.id == entry.area)
                .unwrap_or(AREAS.len());
            let row = rows
                .entry((
                    at,
                    &entry.key,
                    entry.peer.as_deref().unwrap_or(&entry.label),
                ))
                .or_insert_with(|| Row {
                    area: entry.area,
                    key: entry.key.clone(),
                    label: entry.label.clone(),
                    weight: entry.weight,
                    weights: vec![None; captures.len()],
                    values: vec![None; captures.len()],
                    scores: vec![None; captures.len()],
                });
            if entry.peer.is_some() && row.label != entry.label {
                row.label.push_str(" → ");
                row.label.push_str(&entry.label);
            }
            row.weight = row.weight.max(entry.weight);
            row.weights[index] = Some(entry.weight);
            row.values[index] = Some(entry.value);
            row.scores[index] = Some(entry.score());
        }
    }
    let mut rows: Vec<Row> = rows.into_values().collect();
    let area_at = |row: &Row| AREAS.iter().position(|a| a.id == row.area);
    // perf-ok: a stable sort keeps key order for equal scores
    rows.sort_by(|a, b| {
        area_at(a).cmp(&area_at(b)).then_with(|| {
            let by = |x: f64, y: f64| y.partial_cmp(&x).unwrap_or(Ordering::Equal);
            by(a.rank_score(), b.rank_score()).then_with(|| by(a.best(), b.best()))
        })
    });
    rows
}

/// The weighted total of each capture over the rows (a missing reading adds nothing).
pub fn totals(rows: &[Row], captures: usize) -> Vec<f64> {
    (0..captures)
        .map(|c| rows.iter().filter_map(|row| row.scores[c]).sum())
        .collect()
}

fn number(value: Option<f64>, digits: usize) -> String {
    value.map_or("-".into(), |v| format!("{v:.digits$}"))
}

/// `## Scores`: every row per area, no cutoff. `names` label the captures.
pub fn markdown(rows: &[Row], names: &[String]) -> Vec<String> {
    let mut lines = vec![String::new(), "## Scores".into()];
    lines.push(format!(
        "Weighted cost = weight × max(value, 0) / reference. For higher-is-better gauges use weight × max(reference − value, 0) / reference. Lower cost is better. {}.",
        if names.len() > 1 {
            "Rows rank by the lower score of the captures; a reading missing from one counts as 0"
        } else {
            "Rows rank by score"
        }
    ));
    let sums = totals(rows, names.len());
    let total: Vec<String> = names
        .iter()
        .zip(&sums)
        .map(|(n, s)| format!("{n} {s:.2}"))
        .collect();
    lines.push(format!("Total: {}.", total.join(", ")));
    let head: Vec<String> = names
        .iter()
        .map(|n| format!("{n} ×w | {n} value | {n} score"))
        .collect();
    for area in AREAS {
        let own: Vec<&Row> = rows.iter().filter(|row| row.area == area.id).collect();
        if own.is_empty() {
            continue;
        }
        let sum: f64 = own.iter().map(|r| r.rank_score()).sum();
        lines.push(format!(
            "### {} ×{} (rank sum {sum:.2})",
            area.label, area.weight
        ));
        lines.push(format!("| gauge | label | {} |", head.join(" | ")));
        lines.push(format!(
            "|---|---|{}",
            "---:|---:|---:|".repeat(names.len())
        ));
        for row in own {
            let cells: Vec<String> = (0..names.len())
                .map(|c| {
                    format!(
                        "{} | {} | {}",
                        row.weights[c].map_or("-".into(), |w| w.to_string()),
                        number(row.values[c], 3),
                        number(row.scores[c], 3)
                    )
                })
                .collect();
            let key = row.key.split_once(':').map_or(row.key.as_str(), |(_, p)| p);
            lines.push(format!(
                "| {key} | {} | {} |",
                row.label.replace('|', "\\|"),
                cells.join(" | ")
            ));
        }
    }
    lines
}

fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c < ' ' => {
                let _ = std::fmt::Write::write_fmt(&mut out, format_args!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out + "\""
}

fn nullable(value: Option<f64>) -> String {
    value.map_or("null".into(), |v| format!("{v}"))
}

/// The machine-readable score table the ledger builds rows from: `captures`, `totals` and
/// `rows` (area, weight, key, label, per-capture values and scores, rank score), in rank order.
pub fn json(rows: &[Row], names: &[String]) -> String {
    let list = |items: Vec<String>| items.join(",");
    let rows_json = rows.iter().map(|row| {
        format!(
            "{{\"area\":{},\"weight\":{},\"weights\":[{}],\"key\":{},\"label\":{},\"values\":[{}],\"scores\":[{}],\"rank_score\":{}}}",
            quote(row.area),
            row.weight,
            list(row.weights.iter().map(|v| nullable(v.map(f64::from))).collect()),
            quote(&row.key),
            quote(&row.label),
            list(row.values.iter().map(|v| nullable(*v)).collect()),
            list(row.scores.iter().map(|v| nullable(*v)).collect()),
            row.rank_score()
        )
    });
    format!(
        "{{\"version\":1,\"captures\":[{}],\"totals\":[{}],\"rows\":[{}]}}\n",
        list(names.iter().map(|n| quote(n)).collect()),
        list(
            totals(rows, names.len())
                .iter()
                .map(|t| format!("{t}"))
                .collect()
        ),
        list(rows_json.collect())
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: &str, label: &str, value: f64) -> Entry {
        Entry::new(key, label, value, None).unwrap()
    }

    #[test]
    fn cost_is_value_over_reference_times_the_area_weight() {
        let e = entry(
            "profiler:gauges.input_to_photon.keyboard.p99_ns",
            "wm",
            33_400_000.0,
        );
        assert_eq!((e.weight, e.cost), (5, 2.0));
        assert_eq!(e.score(), 10.0);
        let hit = entry("report:gauges.client.direct_scanout_hit_rate", "wm", 0.25);
        assert_eq!(hit.cost, 0.75);
        assert!(Entry::new("profiler:nothing", "x", 1.0, None).is_none());
        assert!(Entry::new("batch:cpu_s", "x", f64::NAN, None).is_none());
    }

    #[test]
    fn wm_ram_weighs_four_above_one_hundred_mib() {
        let key = "report:gauges.all.processes.wm.pss_kib";
        assert_eq!(Entry::new(key, "wm", 1.0, Some(150.0)).unwrap().weight, 4);
        assert_eq!(Entry::new(key, "wm", 1.0, Some(90.0)).unwrap().weight, 1);
    }

    #[test]
    fn two_captures_rank_by_the_lower_score_and_keep_every_row() {
        let a = vec![
            entry("batch:cpu_s", "wm", 10.0),
            entry("batch:pss_mib", "wm", 500.0),
        ];
        let b = vec![
            entry("batch:cpu_s", "wm", 2.0),
            entry("batch:pss_mib", "wm", 100.0),
            entry("batch:judder_p1", "wm", 9.0),
        ];
        let rows = rank(&[a, b]);
        assert_eq!(rows.len(), 3);
        let cpu: Vec<&str> = rows
            .iter()
            .filter(|r| r.area == "cpu")
            .map(|r| r.key.as_str())
            .collect();
        assert_eq!(cpu, ["batch:cpu_s"]);
        let cpu_row = rows.iter().find(|r| r.key == "batch:cpu_s").unwrap();
        assert_eq!(cpu_row.rank_score(), 4.0);
        let judder = rows.iter().find(|r| r.key == "batch:judder_p1").unwrap();
        assert_eq!(judder.rank_score(), 0.0);
        assert_eq!(judder.scores, [None, Some(45.0)]);
        // Areas follow the table order: cpu before ram before frame pacing.
        let order: Vec<&str> = rows.iter().map(|r| r.area).collect();
        assert_eq!(order, ["cpu", "ram", "frame-pacing"]);
    }

    #[test]
    fn markdown_and_json_list_every_row_without_a_cutoff() {
        let many: Vec<Entry> = (0..40)
            .map(|i| {
                entry(
                    "report:gauges.all.processes.other.pss_kib",
                    &format!("p{i}"),
                    1000.0 + f64::from(i),
                )
            })
            .collect();
        let rows = rank(&[many]);
        let names = vec!["a".to_owned()];
        let md = markdown(&rows, &names).join("\n");
        assert_eq!(md.matches("| p").count(), 40);
        assert!(md.contains("### other-process RAM ×1"));
        let text = json(&rows, &names);
        assert_eq!(text.matches("\"area\":\"other-ram\"").count(), 40);
        assert!(text.starts_with("{\"version\":1,\"captures\":[\"a\"]"));
    }

    #[test]
    fn markdown_explains_both_cost_directions_and_uses_actual_capture_weights() {
        let key = "report:gauges.all.processes.wm.pss_kib";
        let captures = [90., 110.].map(|rss| vec![Entry::new(key, "wm", 123., Some(rss)).unwrap()]);
        let rows = rank(&captures);
        assert_eq!(rows[0].weights, [Some(1), Some(4)]);
        let table = markdown(&rows, &["a".into(), "b".into()]).join("\n");
        assert!(table.contains("1 | 123.000"));
        assert!(table.contains("4 | 123.000"));
        assert!(table.contains("max(reference − value, 0)"));
    }
}
