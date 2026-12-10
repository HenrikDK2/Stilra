//! Deterministic lead state machine: observations in, task updates + digest items + actions out.
//! `step` is pure (no git, no clock, no files). Items are the only things that need the lead
//! model; each carries a dedupe key (task, condition, sha) so one fact is reported once.

use super::orch_observe::Seen;
use super::pyjson;
use super::store::TERMINAL;
use crate::common::json::Json;
use std::collections::BTreeMap;

pub const STALL: i64 = 60 * 60;
const NO_BRANCH: i64 = 30 * 60;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub key: String,
    pub task: String,
    pub text: String,
    pub wake: bool,
}

pub type Fields = Vec<(&'static str, String)>;
type Outcome = (Fields, Vec<Item>);
/// (enqueue, branch, task id)
pub type Action = (String, String);

pub fn item(key: String, task: &str, text: String, wake: bool) -> Item {
    Item {
        key,
        task: task.to_string(),
        text,
        wake,
    }
}

pub fn short(sha: Option<&str>) -> String {
    sha.filter(|s| !s.is_empty())
        .unwrap_or("-")
        .chars()
        .take(8)
        .collect()
}

pub fn ago(seconds: i64) -> String {
    if seconds < 3600 {
        return format!("{}m", seconds / 60);
    }

    format!("{}h{:02}m", seconds / 3600, seconds % 3600 / 60)
}

fn text_of<'a>(task: &'a Json, key: &str) -> Option<&'a str> {
    task.get(key).as_str()
}

/// A ready-to-send relay line for task `tid`'s session.
fn tell(tasks: &Json, tid: &str, text: &str) -> String {
    let owner = pyjson::member(tasks.get(tid), "owner")
        .and_then(Json::as_str)
        .map_or_else(|| format!("<{tid} session>"), str::to_string);

    format!("send_message {owner} \"{text}\"")
}

fn from_queue(tid: &str, task: &Json, entry: &Json) -> Option<Outcome> {
    let state = entry.get("state").as_str().unwrap_or("");
    let status = text_of(task, "status").unwrap_or("");
    let owner = text_of(task, "owner").filter(|o| !o.is_empty());

    if state == "merged" && status != "merged" {
        let archive = item(
            format!("{tid}:archive"),
            tid,
            format!("archive_session {}", owner.unwrap_or("-")),
            false,
        );

        return Some((
            vec![("status", "merged".to_string())],
            if owner.is_some() {
                vec![archive]
            } else {
                vec![]
            },
        ));
    }

    if state == "failed" && ["queued", "review", "done"].contains(&status) {
        let detail: String = entry
            .get("detail")
            .as_str()
            .unwrap_or("")
            .chars()
            .take(120)
            .collect();
        let key = format!("{tid}:mergefail:{}", short(text_of(task, "sha")));

        return Some((
            vec![("status", "failed".to_string())],
            vec![item(
                key,
                tid,
                format!("{tid} merge failed: {detail}"),
                true,
            )],
        ));
    }

    if (state == "pending" || state == "running") && status != "queued" {
        return Some((vec![("status", "queued".to_string())], vec![]));
    }

    None
}

fn done_branch(
    tasks: &Json,
    tid: &str,
    task: &Json,
    seen: &Seen,
    actions: &mut Vec<Action>,
) -> Outcome {
    let sha = short(Some(&seen.sha));
    let branch = text_of(task, "branch");

    if !seen.failed.is_empty() {
        let gates: Vec<String> = seen
            .failed
            .iter()
            .map(|g| {
                format!(
                    "{g}={}",
                    seen.gates
                        .iter()
                        .find(|(n, _)| n == g)
                        .map_or("", |(_, v)| v)
                )
            })
            .collect();
        let text = tell(
            tasks,
            tid,
            &format!(
                "{tid}: gate {} failed at {sha}; fix, push, mark done again",
                gates.join(" ")
            ),
        );

        return (
            vec![("status", "failed".to_string())],
            vec![item(format!("{tid}:gate:{sha}"), tid, text, true)],
        );
    }

    if seen.conflict {
        let text = tell(
            tasks,
            tid,
            &format!("{tid}: {sha} conflicts with main; merge origin/main, resolve, push"),
        );

        return (
            vec![("status", "conflict".to_string())],
            vec![item(format!("{tid}:conflict:{sha}"), tid, text, true)],
        );
    }

    let mut items = Vec::new();

    for target in task.get("notify").items().iter().filter_map(Json::as_str) {
        if text_of(tasks.get(target), "listen") != Some("wait") {
            let text = tell(
                tasks,
                target,
                &format!("{tid} done {sha} ({})", branch.unwrap_or("None")),
            );
            items.push(item(format!("{tid}:relay:{target}:{sha}"), tid, text, true));
        }
    }

    if text_of(task, "merge") == Some("auto") && seen.ahead > 0 {
        if text_of(task, "status") != Some("queued") {
            actions.push((branch.unwrap_or("").to_string(), tid.to_string()));
        }

        return (vec![("status", "queued".to_string())], items);
    }

    let text = format!(
        "review {tid} {sha} (+{}): scripts/dev/merge --queue {} --tag {tid}",
        seen.ahead,
        branch.unwrap_or("None")
    );
    items.push(item(format!("{tid}:review:{sha}"), tid, text, true));

    (vec![("status", "review".to_string())], items)
}

fn from_branch(
    tasks: &Json,
    tid: &str,
    task: &Json,
    seen: &Seen,
    now: i64,
    actions: &mut Vec<Action>,
) -> Outcome {
    let status = seen.status.as_deref();
    let sha = short(Some(&seen.sha));
    let base: Fields = vec![("sha", seen.sha.clone())];
    let with = |status: &str, mut fields: Fields| -> Fields {
        fields.push(("status", status.to_string()));

        fields
    };

    if let Some(blocked @ ("blocked" | "waiting")) = status {
        let ask: String = seen.ask.chars().take(200).collect();

        let ask = if ask.is_empty() {
            "(no Worker-Ask)".to_string()
        } else {
            ask
        };
        let text = format!(
            "{tid} {blocked}: {ask} -> reply {}",
            tell(tasks, tid, "<answer>")
        );

        return (
            with(blocked, base),
            vec![item(format!("{tid}:ask:{sha}"), tid, text, true)],
        );
    }

    if status == Some("done") {
        let (more, items) = done_branch(tasks, tid, task, seen, actions);
        let mut fields = base;
        fields.extend(more);

        return (fields, items);
    }

    if now - seen.time > STALL {
        let owner = text_of(task, "owner").unwrap_or("-");
        let text = format!(
            "{tid} stalled: tip {sha} {} old, no status; get_session {owner}",
            ago(now - seen.time)
        );

        return (
            with("stalled", base),
            vec![item(format!("{tid}:stall:{sha}"), tid, text, true)],
        );
    }

    (with("running", base), vec![])
}

/// One pass: (updates by task id, items, actions). Never mutates the inputs.
pub fn step(
    tasks: &Json,
    observed: &BTreeMap<String, Seen>,
    queue: &BTreeMap<String, Json>,
    now: i64,
) -> (Vec<(String, Fields)>, Vec<Item>, Vec<Action>) {
    let (mut updates, mut items, mut actions) = (Vec::new(), Vec::new(), Vec::new());
    let mut after = tasks.clone();
    let mut ids: Vec<&String> = tasks.fields().iter().map(|(k, _)| k).collect();
    ids.sort();

    for tid in ids {
        let task = tasks.get(tid);
        let status = text_of(task, "status").unwrap_or("");
        let owner = text_of(task, "owner").filter(|o| !o.is_empty());

        if let (true, Some(owner)) = (status == "merged", owner) {
            // Merged by `merge` directly (journal + state): archive once, deferred.
            items.push(item(
                format!("{tid}:archive"),
                tid,
                format!("archive_session {owner}"),
                false,
            ));
        }

        if TERMINAL.contains(&status) || status == "planned" {
            continue;
        }

        let entry = text_of(task, "branch").and_then(|b| queue.get(b));
        let mut result = entry.and_then(|e| from_queue(tid, task, e));
        let seen = observed.get(tid);

        if result.is_none() && entry.is_some() && (status == "queued" || status == "failed") {
            // Queued: the runner owns it. Failed: stays failed until the worker pushes again.
            if status == "queued"
                || seen.is_none_or(|s| Some(s.sha.as_str()) == text_of(task, "sha"))
            {
                continue;
            }
        }

        if result.is_none() {
            let Some(seen) = seen else {
                let started = task.get("started").as_f64().map_or(now, |s| s as i64);

                if status == "running" && now - started > NO_BRANCH {
                    let text = format!(
                        "{tid}: no branch {} after dispatch; get_session {}",
                        ago(now - started),
                        text_of(task, "owner").unwrap_or("-")
                    );
                    items.push(item(format!("{tid}:nobranch"), tid, text, true));
                }

                continue;
            };

            result = Some(from_branch(tasks, tid, task, seen, now, &mut actions));
        }

        let (fields, found) = result.unwrap_or_default();
        let fields: Fields = fields
            .into_iter()
            .filter(|(k, v)| text_of(task, k) != Some(v.as_str()))
            .collect();

        if !fields.is_empty() {
            let mut revised = after.get(tid).clone();

            for (key, value) in &fields {
                pyjson::set(&mut revised, key, pyjson::text(value));
            }

            pyjson::set(&mut after, tid, revised);
            updates.push((tid.clone(), fields));
        }

        items.extend(found);
    }

    let mut after_ids: Vec<&String> = after.fields().iter().map(|(k, _)| k).collect();
    after_ids.sort();

    for tid in after_ids {
        let task = after.get(tid);
        let deps_merged = task
            .get("deps")
            .items()
            .iter()
            .all(|d| text_of(after.get(d.as_str().unwrap_or("")), "status") == Some("merged"));

        if text_of(task, "status") == Some("planned") && deps_merged {
            let brief = text_of(task, "brief").unwrap_or("write the brief");
            items.push(item(
                format!("{tid}:dispatch"),
                tid,
                format!("dispatch {tid}: create_session ({brief})"),
                true,
            ));
        }
    }

    (updates, items, actions)
}
