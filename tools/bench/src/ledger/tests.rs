//! Synthetic captures only; never real owner data.

use super::owner::Repo;
use super::{collect, render, status, wm_rss_mib};
use crate::common::json::Json;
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

fn repo() -> Repo {
    Repo::of(&[
        "packages/stilra-wm/core/src/draw.rs",
        "packages/stilra-wm/main/src/render/gpu/kms.rs",
        "packages/stilra-wm/main/src/main.rs",
        "packages/stilra-files/main/src/main.rs",
    ])
}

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
            let rows = collect::rows(&cap, &repo());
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
    let a = collect::rows(&collect::open(&capture(&dir, "one")).unwrap(), &repo());
    let b = collect::rows(&collect::open(&second).unwrap(), &repo());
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

#[test]
fn malformed_inputs_leave_the_prior_ledger_intact() {
    let dir = TempDir::new("ledger-malformed");
    let good = capture(&dir, "good");
    let broken = capture(&dir, "broken");
    let out = dir.write("saved.md", "previous ledger");
    let args = [good, broken, out.to_string_lossy().into_owned()];
    for (name, invalid) in [("report.json", "{"), ("scores.json", r#"{"rows":[false]}"#)] {
        let original = if name == "report.json" {
            REPORT
        } else {
            SCORES
        };

        dir.write(format!("broken/{name}"), invalid);
        assert!(super::ledger(&args).unwrap_err().contains(name));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), "previous ledger");
        dir.write(format!("broken/{name}"), original);
    }

    super::ledger(&args).unwrap();
    assert!(
        std::fs::read_to_string(out)
            .unwrap()
            .contains("captures: 2")
    );
}

#[test]
fn a_failed_ledger_rename_removes_its_staging_file() {
    let dir = TempDir::new("ledger-rename");
    let good = capture(&dir, "good");
    let existing = dir.write("saved.md/evidence", "keep this directory");
    let out = dir.join("saved.md");
    let args = [good, out.to_string_lossy().into_owned()];

    assert!(super::ledger(&args).unwrap_err().contains("saved.md"));
    assert_eq!(
        std::fs::read_to_string(existing).unwrap(),
        "keep this directory"
    );
    assert!(
        !out.with_extension(format!("ledger.{}.partial", std::process::id()))
            .exists()
    );
}

const WRAPPED_SCORES: &str = r#"{"version":1,"captures":["a"],"totals":[3],"rows":[
{"area":"ram","weight":4,"key":"report:gauges.all.processes.wm.pss_kib","label":".stilra-wm-wrap (7)","values":[125000],"scores":[3.0],"rank_score":3},
{"area":"other-ram","weight":1,"key":"report:gauges.all.processes.other.pss_kib","label":".stilra-files-w (8)","values":[44000],"scores":[0.4],"rank_score":0.4},
{"area":"other-ram","weight":1,"key":"report:gauges.all.processes.other.pss_kib","label":"firefox (9)","values":[9000],"scores":[0.1],"rank_score":0.1},
{"area":"vram","weight":3,"key":"profiler:vram.peak_bytes","label":"profiler","values":[5],"scores":[0.2],"rank_score":0.2}]}"#;

const WRAPPED_REPORT: &str = r#"{"gauges":{"all":{"processes":[
 {"name":"firefox","pid":9,"rss_kib":900000,"pss_kib":0},
 {"name":".stilra-wm-wrap","pid":7,"rss_kib":204800,"pss_kib":128000}]}},
"idle_budget":{"cpu":[{"component":"wm","top":[
 {"function":".stilra-wm-wrapped+0x805107","file":"","line":0,"self_cpu_s":2.0},
 {"function":"libc.so.6+0x1","file":"","line":0,"self_cpu_s":1.0}]}]},
"memory":{"owners":[{"name":".stilra-wm-wrap","pid":7,"source":"Vulkan import","peak":10}],
 "heap":{"top":[{"function":".stilra-wm-wrapped+0x3a","location":"?","live_bytes":2048}]}},
"diagnosis":{"hotspots":{"capture":{"work":[
 {"span":"submit","stage":"compose","entries":["render/gpu/kms.rs::submit"],"count":3,"self_ns":2000000000},
 {"span":"submit","stage":"compose","entries":["render/gpu/kms.rs::submit"],"count":3,"self_ns":1000000000}]}}}}"#;

#[test]
fn a_nix_wrapped_wm_keeps_its_rss_and_repo_owners() {
    let dir = TempDir::new("ledger-wrapped");
    dir.write("w/capture.json", "{}");
    dir.write("w/scores.json", WRAPPED_SCORES);
    dir.write("w/report.json", WRAPPED_REPORT);
    let cap = collect::open(&dir.join("w").to_string_lossy()).unwrap();
    let report = Json::parse(WRAPPED_REPORT).unwrap();
    assert_eq!(
        wm_rss_mib(&report),
        Some(200.0),
        "wm row is found by wrapped name"
    );
    let rows = collect::rows(&cap, &repo());
    let file = |entry: &str| {
        rows.iter()
            .find(|r| r.entry.starts_with(entry))
            .unwrap_or_else(|| panic!("{entry} missing"))
            .file
            .clone()
    };
    assert_eq!(
        file("gauges.all.processes.wm.pss_kib"),
        "packages/stilra-wm"
    );
    assert_eq!(file("vram.peak_bytes"), "packages/stilra-wm");
    assert_eq!(file(".stilra-wm-wrapped+0x805107"), "packages/stilra-wm");
    assert_eq!(file(".stilra-wm-wrapped+0x3a"), "packages/stilra-wm");
    assert_eq!(file("libc.so.6+0x1"), "external: client (libc.so.6+0x1)");
    assert_eq!(
        file("submit"),
        "packages/stilra-wm/main/src/render/gpu/kms.rs"
    );
    assert_eq!(file("owners: .stilra-wm-wrap"), "packages/stilra-wm");
    let files = rows
        .iter()
        .find(|r| r.process.starts_with("stilra-files"))
        .unwrap();
    assert_eq!(files.file, "packages/stilra-files");
    let firefox = rows
        .iter()
        .find(|r| r.process.starts_with("firefox"))
        .unwrap();
    assert!(firefox.file.starts_with("external: client"));
    assert!(rows.iter().all(|r| r.process != ".stilra-wm-wrap"));
    // Both spans are rows: the repeat is an `[agg]` view, not dropped.
    assert_eq!(
        rows.iter()
            .filter(|r| r.entry.starts_with("submit"))
            .count(),
        2
    );
    let text = render::ledger(&[(rows, wm_rss_mib(&report))]);
    assert!(text.contains("200.0 MiB (wm RAM ×4 applies)"), "{text}");
}

#[test]
fn lists_longer_than_the_report_summary_are_read_whole() {
    let dir = TempDir::new("ledger-long");
    let top: Vec<String> = (0..60)
        .map(|n| format!(r#"{{"function":"f{n}","file":"/b/packages/stilra-wm/core/src/draw.rs","line":{n},"self_cpu_s":1.0}}"#))
        .collect();
    let sources: Vec<String> = (0..15)
        .map(|n| format!(r#"{{"source":"s{n}","top":[{{"function":"g{n}","file":"","line":0,"self_cpu_s":0.5}}]}}"#))
        .collect();
    let report = format!(
        r#"{{"idle_budget":{{"cpu":[{{"component":"wm","top":[{}],"by_source":[{}]}}]}}}}"#,
        top.join(","),
        sources.join(",")
    );
    dir.write("l/capture.json", "{}");
    dir.write("l/scores.json", SCORES);
    dir.write("l/report.json", report);
    let cap = collect::open(&dir.join("l").to_string_lossy()).unwrap();
    let rows = collect::rows(&cap, &repo());
    let functions = |prefix: &str| {
        rows.iter()
            .filter(|r| r.kind == "function" && r.entry.starts_with(prefix))
            .count()
    };
    assert_eq!(functions("f"), 60);
    assert_eq!(functions("g"), 15);
}
