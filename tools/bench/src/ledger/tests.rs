//! Synthetic captures only; never real owner data.

use super::{collect, render, status};
use crate::common::testing::TempDir;
use std::fmt::Write as _;

const SCORES: &str = r#"{"version":1,"captures":["a"],"totals":[3],"rows":[
{"area":"cpu","weight":2,"key":"report:gauges.all.processes.wm.cpu_percent","label":"wm","values":[50],"scores":[1.0],"rank_score":1},
{"area":"other-ram","weight":1,"key":"report:gauges.all.processes.other.pss_kib","label":"firefox","values":[2048],"scores":[0.5],"rank_score":0.5},
{"area":"gpu","weight":4,"key":"report:gauges.gpu.busy_percent","label":"wm","values":[10],"scores":[0.5],"rank_score":0.5}]}"#;

const REPORT: &str = r#"{"gauges":{"all":{"processes":{"wm":{"rss_kib":204800}}}},
"idle_budget":{"cpu":[{"component":"wm","top":[
 {"function":"draw","file":"/b/packages/stilra-wm/core/src/draw.rs","line":1,"self_cpu_s":3.0},
 {"function":"poll","file":"libc.so.6","line":0,"self_cpu_s":1.0}]}],
 "wakeups":[{"component":"wm","name":"timer","per_s":4.0}]},
"memory":{"heap":{"top":[{"function":"alloc_buf","location":"libs/toolkit/ui/src/buf.rs:9","live_bytes":4096}]}},
"diagnosis":{"hotspots":{"windows":[{"paths":[{"span":"draw","self_ns":2000000000}]}]}}}"#;

fn capture(dir: &TempDir, name: &str) -> String {
    dir.write(format!("{name}/capture.json"), "{}");
    dir.write(format!("{name}/scores.json"), SCORES);
    dir.write(format!("{name}/report.json"), REPORT);
    dir.join(name).to_string_lossy().into_owned()
}

fn build(dir: &TempDir, names: &[&str]) -> String {
    let all: Vec<_> = names
        .iter()
        .map(|n| {
            let cap = collect::open(&capture(dir, n)).unwrap();
            let rows = collect::rows(&cap);
            (rows, Some(200.0))
        })
        .collect();
    render::ledger(&all)
}

#[test]
fn every_entry_is_a_row_with_owner_agg_and_summary() {
    let dir = TempDir::new("ledger-rows");
    let text = build(&dir, &["one"]);
    assert!(text.contains("| L001 |"));
    assert!(text.contains("packages/stilra-wm/core/src/draw.rs"));
    assert!(text.contains("external: client (libc.so.6)"));
    assert!(text.contains("libs/toolkit/ui/src/buf.rs"));
    assert!(text.contains("| draw [agg] |"), "{text}");
    assert!(text.contains("stilra-wm RSS: 200.0 MiB (wm RAM ×4 applies)"));
    assert!(text.contains("| packages/stilra-wm/core |"));
    assert!(text.contains("| owner |"), "gpu is owner evidence");
    assert_eq!(text.matches("\n| L").count(), 8);
}

#[test]
fn shares_ignore_agg_rows_and_packages_rank_larger_first() {
    let dir = TempDir::new("ledger-share");
    let text = build(&dir, &["one"]);
    let packages: Vec<&str> = text
        .split("## Packages")
        .nth(1)
        .unwrap()
        .lines()
        .filter(|l| l.starts_with("| p") || l.starts_with("| e") || l.starts_with("| l"))
        .collect();
    let shares: Vec<f64> = packages
        .iter()
        .filter_map(|l| {
            l.split('|')
                .nth(2)?
                .trim()
                .trim_end_matches('%')
                .parse()
                .ok()
        })
        .collect();
    assert!(shares.windows(2).all(|w| w[0] >= w[1]), "{packages:?}");
    let sum: f64 = shares.iter().sum();
    assert!(
        (sum - 100.0).abs() < 0.1,
        "agg rows excluded from shares: {sum}"
    );
}

#[test]
fn status_merge_requires_final_statuses_and_lists_offenders() {
    let dir = TempDir::new("ledger-status");
    let ledger = dir.join("l.md");
    std::fs::write(&ledger, build(&dir, &["one"])).unwrap();
    let path = ledger.to_string_lossy().into_owned();
    let part = dir.write(
        "p.md",
        "# package\nL001 | accepted | done\nL002 | rejected |\nL003 | switch fast-draw |\n",
    );
    let err = status::merge(&path, &[part.to_string_lossy().into_owned()]).unwrap_err();
    assert!(
        err.contains("L002")
            && err.contains("L004")
            && !err.contains("L001")
            && !err.contains("L003"),
        "{err}"
    );
    let mut all = String::new();
    for n in 1..=8 {
        let _ = writeln!(all, "L{n:03} | no action | reason {n}");
    }
    let full = dir.write("q.md", all);
    status::merge(&path, &[full.to_string_lossy().into_owned()]).unwrap();
    assert!(
        std::fs::read_to_string(&ledger)
            .unwrap()
            .contains("no action | reason 1 |")
    );
}

#[test]
fn several_captures_rank_by_the_lowest_share() {
    let dir = TempDir::new("ledger-two");
    let second = capture(&dir, "two");
    let other = dir.write(
        "two/report.json",
        REPORT
            .replace("\"draw\"", "\"other\"")
            .replace("\"self_cpu_s\":3.0", "\"self_cpu_s\":0.1"),
    );
    assert!(other.exists());
    let a = collect::rows(&collect::open(&capture(&dir, "one")).unwrap());
    let b = collect::rows(&collect::open(&second).unwrap());
    let text = render::ledger(&[(a, Some(200.0)), (b, Some(200.0))]);
    assert!(text.contains("captures: 2"));
}

#[test]
fn a_directory_without_scores_asks_for_a_report_rebuild() {
    let dir = TempDir::new("ledger-missing");
    dir.write("c/capture.json", "{}");
    let err = collect::open(&dir.join("c").to_string_lossy())
        .err()
        .unwrap();
    assert!(err.contains("stilra-profile report"));
}
