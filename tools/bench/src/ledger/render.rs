//! The ledger markdown: summary, proposed packages and one table row per entry.

use super::{Row, owner};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use stilra_score::{WM_RAM_RSS_MIB, WM_RAM_WEIGHT};

pub const COLUMNS: [&str; 9] = [
    "id",
    "entry",
    "owning file",
    "process",
    "cost",
    "score",
    "evidence",
    "status",
    "note",
];

struct Merged {
    row: Row,
    scores: Vec<f64>,
    shares: Vec<f64>,
    costs: Vec<String>,
    agg: bool,
}

impl Merged {
    fn rank_share(&self) -> f64 {
        self.shares.iter().copied().fold(f64::INFINITY, f64::min)
    }

    fn best(&self) -> f64 {
        self.shares.iter().copied().fold(0.0, f64::max)
    }
}

fn cell(text: &str) -> String {
    text.replace(['|', '\n'], "/")
}

/// Rows merged across captures by entry, process and file; shares count only non-`[agg]` rows;
/// several captures rank by the lowest share (a missing one counts as zero).
fn merge(captures: &[(Vec<Row>, Option<f64>)]) -> Vec<Merged> {
    let n = captures.len();
    let mut map: BTreeMap<(String, String, String, String), Merged> = BTreeMap::new();
    for (index, (rows, _)) in captures.iter().enumerate() {
        let total: f64 = rows.iter().filter(|r| !r.agg).map(|r| r.score).sum();
        for r in rows {
            let key = (
                r.kind.to_owned(),
                r.entry.clone(),
                r.process.clone(),
                r.file.clone(),
            );
            let slot = map.entry(key).or_insert_with(|| Merged {
                row: Row {
                    cost: String::new(),
                    ..Row::new(
                        r.kind,
                        stilra_score::area(r.area).unwrap_or(&stilra_score::AREAS[0]),
                        r.entry.clone(),
                        r.file.clone(),
                        r.process.clone(),
                        String::new(),
                    )
                },
                scores: vec![0.0; n],
                shares: vec![0.0; n],
                costs: vec!["-".into(); n],
                agg: true,
            });
            slot.scores[index] = r.score;
            slot.shares[index] = if r.agg || total <= 0.0 {
                0.0
            } else {
                r.score / total
            };
            slot.costs[index].clone_from(&r.cost);
            slot.agg &= r.agg;
            slot.row.area = r.area;
            slot.row.owner_evidence = r.owner_evidence;
        }
    }
    let mut rows: Vec<Merged> = map.into_values().collect();
    // perf-ok: ranking is one sort of the finished table
    rows.sort_by(|a, b| {
        let by = |x: f64, y: f64| y.partial_cmp(&x).unwrap_or(std::cmp::Ordering::Equal);
        by(a.rank_share(), b.rank_share())
            .then(by(a.best(), b.best()))
            .then_with(|| a.row.entry.cmp(&b.row.entry))
    });
    rows
}

fn percent(share: f64) -> String {
    format!("{:.2}%", share * 100.0)
}

fn top(
    rows: &[Merged],
    key: impl Fn(&Merged) -> String,
    limit: usize,
) -> Vec<(String, f64, usize)> {
    let mut sums: BTreeMap<String, (f64, usize)> = BTreeMap::new();
    for row in rows {
        let slot = sums.entry(key(row)).or_default();
        slot.1 += 1;
        if !row.agg {
            slot.0 += row.rank_share();
        }
    }
    let mut list: Vec<_> = sums.into_iter().map(|(k, (s, n))| (k, s, n)).collect();
    // perf-ok: one sort of the finished summary
    list.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    list.truncate(limit);
    list
}

fn rss_line(captures: &[(Vec<Row>, Option<f64>)]) -> String {
    let parts: Vec<String> = captures
        .iter()
        .map(|(_, rss)| match rss {
            Some(mib) => format!(
                "{mib:.1} MiB (wm RAM ×{WM_RAM_WEIGHT} {})",
                if *mib > WM_RAM_RSS_MIB {
                    "applies"
                } else {
                    "does not apply"
                }
            ),
            None => "unknown (wm RAM ×4 does not apply)".to_owned(),
        })
        .collect();
    parts.join(", ")
}

pub fn ledger(captures: &[(Vec<Row>, Option<f64>)]) -> String {
    let rows = merge(captures);
    let aggs = rows.iter().filter(|r| r.agg).count();
    let mut out = String::from("# Ledger\n\n");
    let _ = writeln!(
        out,
        "- Rows: {} ({aggs} `[agg]`, excluded from share sums); captures: {}.",
        rows.len(),
        captures.len()
    );
    let _ = writeln!(out, "- stilra-wm RSS: {}.", rss_line(captures));
    out += "- Top owning files: ";
    let files = top(&rows, |r| r.row.file.clone(), 10);
    out += &files
        .iter()
        .map(|(f, s, _)| format!("{f} {}", percent(*s)))
        .collect::<Vec<_>>()
        .join(", ");
    out += "\n\n## Packages\n\nDisjoint by owning crate or file prefix, larger first.\n\n| package | share | rows |\n|---|---:|---:|\n";
    for (package, share, count) in top(&rows, |r| owner::package(&r.row.file), usize::MAX) {
        let _ = writeln!(out, "| {package} | {} | {count} |", percent(share));
    }
    let _ = write!(
        out,
        "\n## Rows\n\n| {} |\n|{}\n",
        COLUMNS.join(" | "),
        "---|".repeat(COLUMNS.len())
    );
    for (index, row) in rows.iter().enumerate() {
        let tag = if row.agg { " [agg]" } else { "" };
        let scores: Vec<String> = row.scores.iter().map(|s| format!("{s:.3}")).collect();
        let evidence = if row.row.owner_evidence {
            "owner"
        } else {
            "cloud"
        };
        let _ = writeln!(
            out,
            "| L{:03} | {}{tag} | {} | {} | {} | {} | {evidence} | open |  |",
            index + 1,
            cell(&row.row.entry),
            cell(&row.row.file),
            cell(&row.row.process),
            cell(&row.costs.join(" / ")),
            scores.join(" / "),
        );
    }
    out
}
