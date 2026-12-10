//! Ported from the Python ledger tests: content-free rows, walk/triggers/breaks, Codex rollouts,
//! legacy ledger merge and copy dedupe, TSV round trip, replay levers, ratio fits, first merge.

use super::ledger_fixtures::{claude_lines, codex_lines};
use super::ledger_guard::{first_merge, session_guards};
use super::ledger_load::{load, load_all};
use super::ledger_replay::replay;
use super::ledger_row::Row;
use super::ledger_walk::{Call, cost, fit_ratios, walk};
use std::path::PathBuf;

fn write(name: &str, lines: &[String]) -> String {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("stilra-ledger-{}-{number}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path: PathBuf = dir.join(name);
    std::fs::write(&path, lines.join("\n") + "\n").expect("write fixture");

    path.to_string_lossy().into_owned()
}

fn claude_calls() -> Vec<Call> {
    let rows = load(&write("abcdef12-x.jsonl", &claude_lines())).expect("load");

    walk(&rows).remove(0).1
}

#[test]
fn claude_rows_are_one_call_per_message_and_content_free() {
    let rows = load(&write("abcdef12-x.jsonl", &claude_lines())).expect("load");
    let calls: Vec<&Row> = rows.iter().filter(|row| row.kind == "call").collect();

    assert_eq!(calls.len(), 4);
    assert_eq!(
        (calls[0].cache_write, calls[0].write_1h, calls[0].reasoning),
        (20000, 20000, 100)
    );
    assert_eq!(calls[0].name, "Bash");
    let used = rows
        .iter()
        .find(|row| row.kind == "tool_use")
        .expect("tool use");
    assert_eq!((used.cls.as_str(), used.key.len()), ("docs", 10));
    assert!(rows.iter().any(|row| row.kind == "notification"));
    assert!(rows.iter().any(|row| row.kind == "hook"));
    let classes: Vec<&str> = rows
        .iter()
        .filter(|row| row.kind == "tool_result")
        .map(|row| row.cls.as_str())
        .collect();
    assert_eq!(classes, ["docs", "refusal"]);
    let text: Vec<String> = rows.iter().map(Row::tsv).collect();
    assert!(!text.join("\n").contains("SECRET") && !text.join("\n").contains("AGENTS"));
}

#[test]
fn walk_finds_triggers_breaks_and_refusals() {
    let calls = claude_calls();
    let causes: Vec<&str> = calls.iter().map(|call| call.cause.as_str()).collect();

    assert_eq!(causes, ["session start", "", "", "ttl expiry"]);
    assert_eq!(calls[2].trigger, "notification");
    assert_eq!(calls[1].turn, calls[0].turn);
    assert!((session_guards(&calls).refusals - 1.0).abs() < f64::EPSILON);
}

#[test]
fn codex_rollout_rows() {
    let rows = load(&write(
        "rollout-2026-12-10T09-00-00-0199abcd.jsonl",
        &codex_lines(),
    ))
    .expect("load");
    let calls: Vec<&Row> = rows.iter().filter(|row| row.kind == "call").collect();

    assert_eq!(calls.len(), 2);
    assert_eq!(
        (calls[0].input, calls[0].cache_read, calls[0].reasoning),
        (1000, 0, 20)
    );
    assert_eq!((calls[1].input, calls[1].cache_read), (300, 1000));
    assert_eq!(
        (calls[0].model.as_str(), calls[0].name.as_str()),
        ("gpt-5-codex", "shell")
    );
    assert_eq!((calls[0].bytes, calls[1].bytes), (4, 2));
    let kinds: Vec<&str> = rows.iter().map(|row| row.kind.as_str()).collect();
    assert!(
        kinds.iter().position(|kind| *kind == "call")
            < kinds.iter().position(|kind| *kind == "tool_use")
    );
    let used = rows
        .iter()
        .find(|row| row.kind == "tool_use")
        .expect("tool use");
    assert_eq!(used.cls, "file reads");
    assert_eq!(rows[0].session, "0199abcd");
    assert!(
        !rows
            .iter()
            .map(Row::tsv)
            .collect::<Vec<_>>()
            .join("\n")
            .contains("SECRET")
    );
    assert!((cost(calls[1]) - (300.0 * 1.25 + 1000.0 * 0.125 + 50.0 * 10.0) / 1e6).abs() < 1e-12);
}

#[test]
fn legacy_ledger_merges_blocks_and_dedupes_copies() {
    let header = "session\tts\tkind\tmodel\tinput\tcache_read\tcache_write\toutput\tname\tbytes";
    let own = [
        "aaaa\t2026-12-09T08:00:00.000Z\tuser\t\t\t\t\t\t\t100",
        "aaaa\t2026-12-09T08:00:01.000Z\tcall\tclaude-opus-5-5\t2\t0\t50000\t200\ttext\t0",
        "aaaa\t2026-12-09T08:00:02.000Z\tcall\tclaude-opus-5-5\t0\t0\t0\t0\ttext\t40",
        "aaaa\t2026-12-09T08:00:02.000Z\ttool_use\t\t\t\t\t\tBash:cat AGENTS.md\t20",
        "aaaa\t2026-12-09T08:00:03.000Z\ttool_result\t\t\t\t\t\tBash\t9000",
        "aaaa\t2026-12-09T08:00:04.000Z\tcall\tclaude-opus-5-5\t2\t50000\t4000\t100\ttext\t10",
    ];
    let extra =
        "bbbbbbbb\t2026-12-09T09:00:00.000Z\tcall\tclaude-opus-5-5\t2\t54000\t500\t10\ttext\t0";
    let mut lines = vec![header.to_string()];
    lines.extend(own.iter().map(ToString::to_string));
    lines.extend(own.iter().map(|line| format!("bbbbbbbb{}", &line[4..])));
    lines.push(extra.to_string());
    let path = write("lead-calls.tsv", &lines);
    let raw: Vec<Row> = load_all(std::slice::from_ref(&path), true)
        .expect("raw")
        .into_iter()
        .filter(|r| r.kind == "call")
        .collect();

    assert_eq!(raw.len(), 5);
    assert_eq!((raw[0].bytes, raw[0].name.as_str()), (40, "Bash"));
    let rows = load_all(&[path], false).expect("deduped");
    let read: i64 = rows
        .iter()
        .filter(|row| row.kind == "call")
        .map(|row| row.cache_read)
        .sum();
    assert_eq!(read, 104_000);
    assert!(
        rows.iter()
            .filter(|row| row.cache_read == 50_000)
            .all(|row| row.session == "aaaa")
    );
    let result = rows
        .iter()
        .find(|row| row.kind == "tool_result")
        .expect("result");
    assert_eq!(result.cls, "docs");
}

#[test]
fn ledger_round_trips_through_tsv() {
    let rows = load(&write("abcdef12-x.jsonl", &claude_lines())).expect("load");
    let mut lines = vec![super::ledger_load::header()];
    lines.extend(rows.iter().map(Row::tsv));
    let again = load(&write("ledger.tsv", &lines)).expect("reload");
    let key = |row: &Row| (row.kind.clone(), row.context(), row.bytes, row.cls.clone());

    assert_eq!(
        again.iter().map(key).collect::<Vec<_>>(),
        rows.iter().map(key).collect::<Vec<_>>()
    );
}

#[test]
fn replay_levers() {
    let sessions = vec![("abcdef12".to_string(), claude_calls())];
    let run = |spec: &str| replay(&sessions, &[spec.to_string()]).expect("replay");
    let (before, after, calls, kept) = replay(&sessions, &[]).expect("identity");

    assert!((before - after).abs() < 1e-12 && calls == kept);
    assert!(run("shrink:result:Bash=0").1 < before);
    assert!(run("nobreak:ttl expiry").1 < before);
    assert!(run("prefix:-1000").1 < before);
    assert_eq!(run("drop-calls:text").3, 2);
    assert_eq!(run("trim-turns:notification=0").3, 2);
    assert!((run("rotate:1000000=5000").1 - before).abs() < 1e-12);
    assert!((run("rotate:21000=5000").1 - before).abs() > 1e-9);
    assert!(replay(&sessions, &["bogus:1".to_string()]).is_err());
}

#[test]
fn fit_ratios_per_source() {
    let mut steps = vec![("result:A".to_string(), 2000.0, 1000.0, 0.0); 5];
    steps.extend(vec![("result:B".to_string(), 3000.0, 1000.0, 0.0); 2]);
    let ratios = fit_ratios(&steps);

    assert!((ratios["result:A"] - 2.0).abs() < f64::EPSILON);
    assert!(!ratios.contains_key("result:B"));
    assert!((ratios["*"] - 2.0).abs() < f64::EPSILON);
}

#[test]
fn first_merge_counts_green_landings() {
    let subjects: Vec<String> = [
        "lead: 03:54 CPU merge FAILED (gate 913 s)",
        "lead: CPU MERGED abc",
        "lead: FK MERGED def",
        "lead: handoff 07:25 (HF failed gate, PFB3)",
        "lead: HF MERGED 123",
    ]
    .iter()
    .map(ToString::to_string)
    .collect();

    assert_eq!(
        first_merge(&subjects),
        (vec!["CPU".to_string(), "FK".into(), "HF".into()], 1)
    );
}
