//! `orchestrate run|tick|wait`: poll branches, advance DAG, wake lead with digest.

use super::args::Args;
use super::store::{DIR, Store, TERMINAL};
use super::{clock, journal, orch, orch_digest, orch_observe, pyjson, queue, util};
use crate::common::{Result, json::Json, repo};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

fn status_of(task: &Json) -> &str {
    task.get("status").as_str().unwrap_or("")
}

fn enqueue(root: &Path, branch: &str, tid: &str, runner: bool) -> Result<()> {
    queue::enqueue(
        &[branch.to_string()],
        &[tid.to_string()],
        "orchestrate",
        None,
        &[],
    )?;

    if runner {
        let log = OpenOptions::new()
            .create(true)
            .append(true)
            .open(root.join(".target/lead/queue-runner.log"))
            .map_err(|e| e.to_string())?;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        Command::new(exe)
            .arg0(queue::merge_name())
            .args(["merge", "--queue", branch, "--tag", tid])
            .current_dir(root)
            .stdin(Stdio::null())
            .stdout(log.try_clone().map_err(|e| e.to_string())?)
            .stderr(log)
            .process_group(0)
            .spawn()
            .map_err(|e| e.to_string())?;
    }

    Ok(())
}

/// One pass: the digest text (empty when nothing needs the lead) and the live count.
pub fn tick(root: &Path, now: Option<i64>, fetch: bool, runner: bool) -> Result<(String, usize)> {
    let now = now.unwrap_or_else(|| i64::try_from(util::now()).unwrap_or(0));
    let mut store = Store::open(root, u64::try_from(now).unwrap_or(0))?;
    let live: Vec<(String, String, String)> = store
        .tasks
        .fields()
        .iter()
        .filter(|(_, t)| !TERMINAL.contains(&status_of(t)) && status_of(t) != "planned")
        .filter_map(|(tid, t)| {
            let branch = t.get("branch").as_str().filter(|b| !b.is_empty())?;
            let base = t
                .get("base")
                .as_str()
                .or_else(|| t.get("base_branch").as_str())
                .unwrap_or("");
            Some((tid.clone(), branch.to_string(), base.to_string()))
        })
        .collect();
    let mut branches: Vec<String> = live.iter().map(|(_, b, _)| b.clone()).collect();

    for (_, _, base) in &live {
        if !base.is_empty() && base != "main" && !base.starts_with("origin/") {
            branches.push(base.clone());
        } else if let Some(stripped) = base.strip_prefix("origin/")
            && stripped != "main"
        {
            branches.push(stripped.to_string());
        }
    }

    let present = if fetch && !branches.is_empty() {
        orch_observe::fetch(root, &branches)
    } else {
        live.iter().map(|(_, b, _)| b.clone()).collect()
    };
    let observed: BTreeMap<String, orch_observe::Seen> = live
        .iter()
        .filter(|(_, branch, _)| present.contains(branch))
        .filter_map(|(tid, branch, base)| {
            orch_observe::observe_base(root, branch, Some(base)).map(|seen| (tid.clone(), seen))
        })
        .collect();
    let (updates, items, actions) = orch::step(
        &store.tasks,
        &observed,
        &orch_observe::queue_entries(root),
        now,
    );

    let mut updates = updates;
    updates.sort_by(|a, b| a.0.cmp(&b.0));

    for (tid, fields) in &updates {
        let old = status_of(store.tasks.get(tid)).to_string();
        let given: Vec<(String, Json)> = fields
            .iter()
            .map(|(k, v)| ((*k).to_string(), pyjson::text(v)))
            .collect();
        store.set_task(tid, "orchestrate", &given)?;
        let task = store.tasks.get(tid);
        let new = status_of(task).to_string();

        if new != old {
            journal::append(
                root,
                &format!(
                    "orchestrate: {tid} {old} -> {new} {}",
                    orch::short(task.get("sha").as_str())
                ),
                None,
            )?;
        }
    }

    for (branch, tid) in &actions {
        enqueue(root, branch, tid, runner)?;
        journal::append(
            root,
            &format!("orchestrate: {tid} queued {branch} (merge=auto)"),
            None,
        )?;
    }

    let (selected, memory) = orch_digest::select(&items, &store.load("orchestrator.json"), now);
    store.save("orchestrator.json", &memory)?;
    let alive = store
        .tasks
        .fields()
        .iter()
        .filter(|(_, t)| !TERMINAL.contains(&status_of(t)))
        .count();
    store.commit()?;

    if selected.is_empty() {
        return Ok((String::new(), alive));
    }

    let stamp = clock::short_utc(u64::try_from(now).unwrap_or(0));
    let (text, rest) = orch_digest::digest(&selected, &stamp);
    fs::write(
        root.join(DIR).join("digest-full.txt"),
        rest.join("\n") + "\n",
    )
    .map_err(|error| error.to_string())?;

    Ok((text, alive))
}

fn hours_deadline(hours: f64) -> Instant {
    Instant::now() + Duration::from_secs_f64(hours * 3600.0)
}

fn run_loop(root: &Path, interval: usize, hours: f64, runner: bool) -> Result<String> {
    let deadline = hours_deadline(hours);

    loop {
        let (text, alive) = tick(root, None, true, runner)?;

        if !text.is_empty() {
            return Ok(text);
        }

        if alive == 0 {
            return Ok(
                "orchestrate: no live tasks; idle (restart after the next dispatch)".to_string(),
            );
        }

        if Instant::now() > deadline {
            return Ok(format!(
                "orchestrate: heartbeat, {alive} live task(s), nothing needs the lead; re-run"
            ));
        }

        std::thread::sleep(Duration::from_secs(interval as u64));
    }
}

fn wait(
    root: &Path,
    branches: &[String],
    until: &[&str],
    interval: usize,
    hours: f64,
) -> (u8, String) {
    let deadline = hours_deadline(hours);
    let tasks = orch_observe::load_tasks(root);

    loop {
        orch_observe::fetch(root, branches);

        for branch in branches {
            let base = orch_observe::task_base_for_branch(branch, &tasks);

            if let Some(seen) = orch_observe::observe_base(root, branch, base.as_deref())
                && seen.status.as_deref().is_some_and(|s| until.contains(&s))
            {
                let sha: String = seen.sha.chars().take(8).collect();

                return (
                    0,
                    format!(
                        "{branch} {} {sha} {}",
                        seen.status.unwrap_or_default(),
                        seen.ask
                    )
                    .trim()
                    .to_string(),
                );
            }
        }

        if Instant::now() > deadline {
            let mut sorted = until.to_vec();
            sorted.sort_unstable();

            return (
                3,
                format!(
                    "wait: timeout after {hours:?} h; nothing in {}",
                    sorted.join(",")
                ),
            );
        }

        std::thread::sleep(Duration::from_secs(interval as u64));
    }
}

fn execute(args: &[String]) -> Result<u8> {
    let Some((command, rest)) = args.split_first() else {
        return Err("usage: orchestrate {run,tick,wait} ...".to_string());
    };

    let parsed = Args::parse(
        rest,
        &["--interval", "--hours", "--until", "--now"],
        &["--no-runner", "--no-fetch"],
    )?;
    let root = repo::root();
    std::env::set_current_dir(root).map_err(|e| e.to_string())?;
    let interval = parsed.number("--interval", 120)?;
    let hours: f64 = parsed.value("--hours").map_or(Ok(6.0), |h| {
        h.parse()
            .map_err(|_| format!("--hours: invalid number {h:?}"))
    })?;

    match command.as_str() {
        "run" => println!(
            "{}",
            run_loop(root, interval, hours, !parsed.flag("--no-runner"))?
        ),
        "tick" => {
            let now = parsed
                .value("--now")
                .map(|n| {
                    n.parse::<i64>()
                        .map_err(|_| format!("--now: invalid number {n:?}"))
                })
                .transpose()?;
            let (text, alive) = tick(
                root,
                now,
                !parsed.flag("--no-fetch"),
                !parsed.flag("--no-runner"),
            )?;
            println!(
                "{}",
                if text.is_empty() {
                    format!("orchestrate: nothing for the lead ({alive} live)")
                } else {
                    text
                }
            );
        }
        "wait" => {
            if parsed.positional.is_empty() {
                return Err("wait: BRANCH... required".to_string());
            }

            let until: Vec<&str> = parsed
                .value("--until")
                .unwrap_or("done,blocked,waiting")
                .split(',')
                .collect();
            let (code, text) = wait(root, &parsed.positional, &until, interval, hours);
            println!("{text}");
            return Ok(code);
        }
        other => {
            return Err(format!(
                "invalid choice: {other:?} (choose from 'run', 'tick', 'wait')"
            ));
        }
    }

    Ok(0)
}

pub fn run(args: &[String]) -> ExitCode {
    match execute(args) {
        Ok(code) => ExitCode::from(code),
        Err(message) => {
            eprintln!("{message}");

            ExitCode::FAILURE
        }
    }
}
