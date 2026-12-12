//! Fault histories for the deterministic orchestrator core.

use super::orch::*;
use super::orch_digest::{DIGEST_BYTES, digest, select};
use super::orch_observe::Seen;
use crate::common::json::Json;
use std::collections::BTreeMap;

const NOW: i64 = 2_000_000_000;

fn tasks(text: &str) -> Json {
    Json::parse(text).unwrap()
}

fn seen(status: &str, age: i64) -> Seen {
    Seen {
        sha: "abcdef0123456789".to_string(),
        time: NOW - age,
        ahead: 1,
        status: Some(status.to_string()),
        ..Seen::default()
    }
}

fn pass(
    tasks: &Json,
    seen: Seen,
    queue: &BTreeMap<String, Json>,
) -> (Vec<(String, Fields)>, Vec<Item>, Vec<Action>) {
    step(
        tasks,
        &BTreeMap::from([("A".to_string(), seen)]),
        queue,
        NOW,
    )
}

const RUNNING: &str =
    r#"{"A":{"status":"running","branch":"worker/a","owner":"sA","merge":"review"}}"#;

#[test]
fn lost_done_message_is_found_and_reported_once() {
    let (updates, items, _) = pass(&tasks(RUNNING), seen("done", 60), &BTreeMap::new());
    assert_eq!(
        updates[0].1.iter().find(|(k, _)| *k == "status").unwrap().1,
        "review"
    );
    assert!(items.iter().any(|i| i.key == "A:review:abcdef01"));

    let (first, memory) = select(&items, &Json::Obj(vec![]), NOW);
    let (again, _) = select(&items, &memory, NOW + 60);
    assert_eq!(first.len(), items.len());
    assert!(again.is_empty(), "the same fact must not be reported twice");
}

#[test]
fn stalled_worker_is_reported_once_then_recovers() {
    let (updates, items, _) = pass(
        &tasks(RUNNING),
        seen("working", STALL + 1),
        &BTreeMap::new(),
    );
    assert!(
        items
            .iter()
            .any(|i| i.text.starts_with("A stalled: tip abcdef01 1h00m old"))
    );
    assert!(
        updates[0]
            .1
            .iter()
            .any(|(k, v)| *k == "status" && v == "stalled")
    );

    let (updates, items, _) = pass(&tasks(RUNNING), seen("working", 60), &BTreeMap::new());
    assert!(items.is_empty());
    assert!(
        updates[0]
            .1
            .iter()
            .any(|(k, v)| *k == "status" && v == "running" || *k == "sha" && !v.is_empty())
    );
}

#[test]
fn failed_gate_and_conflict_are_sent_back_never_queued() {
    let auto = RUNNING.replace("review", "auto");
    let mut red = seen("done", 60);
    red.failed = vec!["lint".to_string()];
    red.gates = vec![("lint".to_string(), "1".to_string())];
    let (updates, items, actions) = pass(&tasks(&auto), red, &BTreeMap::new());
    assert!(actions.is_empty() && items[0].text.contains("gate lint=1 failed at abcdef01"));
    assert!(
        updates[0]
            .1
            .iter()
            .any(|(k, v)| *k == "status" && v == "failed")
    );

    let mut clash = seen("done", 60);
    clash.conflict = true;
    let (updates, items, actions) = pass(&tasks(&auto), clash, &BTreeMap::new());
    assert!(actions.is_empty() && items[0].text.contains("conflicts with main"));
    assert!(
        updates[0]
            .1
            .iter()
            .any(|(k, v)| *k == "status" && v == "conflict")
    );
}

#[test]
fn auto_merge_queues_once_and_the_queue_owns_it_afterwards() {
    let auto = tasks(&RUNNING.replace("review", "auto"));
    let (_, items, actions) = pass(&auto, seen("done", 60), &BTreeMap::new());
    assert_eq!(actions, [("worker/a".to_string(), "A".to_string())]);
    assert!(items.is_empty(), "auto merge needs no model turn");

    let queued = tasks(
        &RUNNING
            .replace("running", "queued")
            .replace("review", "auto"),
    );
    let entry = BTreeMap::from([(
        "worker/a".to_string(),
        Json::parse(r#"{"state":"running"}"#).unwrap(),
    )]);
    let (updates, _, actions) = pass(&queued, seen("done", 60), &entry);
    assert!(updates.is_empty() && actions.is_empty());

    let merged = Json::parse(r#"{"state":"merged"}"#).unwrap();
    let (updates, items, _) = pass(
        &queued,
        seen("done", 60),
        &BTreeMap::from([("worker/a".to_string(), merged)]),
    );
    assert!(
        updates[0]
            .1
            .iter()
            .any(|(k, v)| *k == "status" && v == "merged")
    );
    assert_eq!(items[0].text, "archive_session sA");
    assert!(!items[0].wake);
}

#[test]
fn deferred_items_wait_for_a_waking_one_or_the_timeout() {
    let quiet = item(
        "A:archive".to_string(),
        "A",
        "archive_session sA".to_string(),
        false,
    );
    let (out, memory) = select(std::slice::from_ref(&quiet), &Json::Obj(vec![]), NOW);
    assert!(out.is_empty());

    let loud = item("B:ask".to_string(), "B", "B blocked".to_string(), true);
    let (out, memory) = select(&[loud], &memory, NOW + 10);
    assert_eq!(out.len(), 2, "the waking item carries the deferred one");
    assert!(memory.get("deferred").items().is_empty());

    let (out, _) = select(&[quiet], &Json::Obj(vec![]), NOW);
    assert!(out.is_empty());
    let deferred = concat!(
        r#"{"emitted":{},"deferred":"#,
        r#"[{"key":"k","task":"A","text":"t","wake":false,"since":1}]}"#
    );
    let (again, _) = select(&[], &Json::parse(deferred).unwrap(), NOW);
    assert_eq!(again.len(), 1, "an overdue deferred item wakes the lead");
}

#[test]
fn digest_is_bounded_and_overflow_is_named() {
    let items: Vec<Item> = (0..40)
        .map(|n| {
            item(
                format!("k{n}"),
                "A",
                format!("item number {n} with some padding text"),
                true,
            )
        })
        .collect();
    let (text, rest) = digest(&items, "01-01 00:00Z");

    assert!(text.len() <= DIGEST_BYTES + 60, "{}", text.len());
    assert!(
        !rest.is_empty()
            && text.contains(&format!(
                "+{} more: .target/lead/state/digest-full.txt",
                rest.len()
            ))
    );
}

#[test]
fn test_resolve_base() {
    use super::orch_observe::resolve_base;
    assert_eq!(resolve_base(None), "origin/main");
    assert_eq!(resolve_base(Some("")), "origin/main");
    assert_eq!(resolve_base(Some("main")), "origin/main");
    assert_eq!(resolve_base(Some("origin/main")), "origin/main");
    assert_eq!(resolve_base(Some("worker/b")), "origin/worker/b");
    assert_eq!(resolve_base(Some("origin/worker/b")), "origin/worker/b");
    assert_eq!(resolve_base(Some("refs/heads/foo")), "refs/heads/foo");
}

#[test]
fn test_task_base_for_branch() {
    use super::orch_observe::task_base_for_branch;
    let json =
        Json::parse(r#"{"A":{"branch":"worker/a","base":"worker/b"},"B":{"branch":"worker/b"}}"#)
            .unwrap();
    assert_eq!(
        task_base_for_branch("worker/a", &json).as_deref(),
        Some("worker/b")
    );
    assert_eq!(task_base_for_branch("worker/b", &json), None);
}
