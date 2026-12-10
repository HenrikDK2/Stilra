//! Persistent FIFO merge queue `.target/lead/queue.json`: one merge at a time, survives restarts.
//! `qlock` guards edits; `runner.lock` is held by the one process draining the queue.

use super::lead_git::git;
use super::{merge, preflight, pyjson};
use crate::common::{Result, json::Json, repo};
use std::fs::{self, File, OpenOptions};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

const DIR: &str = ".target/lead";

/// Process name of a spawned merge: the lead Stop hook recognizes a running merge by it.
pub fn merge_name() -> PathBuf {
    repo::root().join("scripts/dev/merge")
}

pub struct Paths {
    file: PathBuf,
    qlock: PathBuf,
    runner: PathBuf,
}

pub fn paths() -> Result<Paths> {
    let base = repo::root().join(DIR);
    fs::create_dir_all(&base).map_err(|error| error.to_string())?;

    Ok(Paths {
        file: base.join("queue.json"),
        qlock: base.join("qlock"),
        runner: base.join("runner.lock"),
    })
}

fn open_lock(path: &PathBuf) -> Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|error| error.to_string())
}

fn locked(path: &PathBuf) -> Result<File> {
    let file = open_lock(path)?;
    file.lock().map_err(|error| error.to_string())?;

    Ok(file)
}

pub fn load(path: &PathBuf) -> Vec<Json> {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| Json::parse(&text).ok())
        .map(|json| json.items().to_vec())
        .unwrap_or_default()
}

fn save(path: &PathBuf, entries: &[Json]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(
        &tmp,
        pyjson::dumps(&Json::Arr(entries.to_vec()), Some(1), false),
    )
    .map_err(|error| error.to_string())?;

    fs::rename(&tmp, path).map_err(|error| error.to_string())
}

fn field(entry: &Json, key: &str) -> String {
    pyjson::text_of(entry.get(key))
}

/// Append pending entries; `message` (one branch only) replaces the built squash message.
pub fn enqueue(
    branches: &[String],
    tags: &[String],
    note: &str,
    message: Option<&str>,
    skips: &[String],
) -> Result<()> {
    let at = paths()?;
    let _guard = locked(&at.qlock)?;
    let mut entries = load(&at.file);

    for (index, branch) in branches.iter().enumerate() {
        let known = entries.iter().any(|e| {
            field(e, "branch") == *branch
                && ["pending", "running"].contains(&field(e, "state").as_str())
        });

        if known {
            continue;
        }

        let tag = tags
            .get(index)
            .cloned()
            .unwrap_or_else(|| branch.rsplit('/').next().unwrap_or(branch).to_string());
        let mut entry = Json::Obj(Vec::new());

        for (key, value) in [
            ("branch", branch.as_str()),
            ("tag", &tag),
            ("note", note),
            ("state", "pending"),
        ] {
            pyjson::set(&mut entry, key, pyjson::text(value));
        }

        if !skips.is_empty() {
            pyjson::set(&mut entry, "skip", pyjson::strings(skips));
        }

        pyjson::set(&mut entry, "detail", pyjson::text(""));

        if let Some(text) = message.filter(|text| !text.is_empty()) {
            pyjson::set(&mut entry, "message", pyjson::text(text));
        }

        entries.push(entry);
    }

    save(&at.file, &entries)
}

pub fn status_lines() -> Result<Vec<String>> {
    let at = paths()?;
    let entries = load(&at.file);

    let alive = match open_lock(&at.runner)?.try_lock() {
        Ok(()) => "no runner",
        Err(_) => "runner active",
    };

    let pending = entries
        .iter()
        .filter(|e| field(e, "state") == "pending")
        .count();
    let mut rows = vec![format!("queue: {pending} pending, {alive}")];

    for (index, entry) in entries.iter().enumerate() {
        let row = format!(
            "{} {:<7} {} {} {}",
            index + 1,
            field(entry, "state"),
            field(entry, "tag"),
            field(entry, "branch"),
            field(entry, "detail")
        );
        rows.push(row.chars().take(160).collect());
    }

    Ok(rows)
}

/// Mark the oldest pending entry running and return it; `None` once the queue is drained.
fn claim(at: &Paths) -> Result<Option<Json>> {
    let _guard = locked(&at.qlock)?;
    let mut entries = load(&at.file);
    let Some(entry) = entries.iter_mut().find(|e| field(e, "state") == "pending") else {
        return Ok(None);
    };

    pyjson::set(entry, "state", pyjson::text("running"));
    let claimed = entry.clone();
    save(&at.file, &entries)?;

    Ok(Some(claimed))
}

fn finish(at: &Paths, entry: &Json, state: &str, detail: &str) -> Result<()> {
    let _guard = locked(&at.qlock)?;
    let mut entries = load(&at.file);

    for found in &mut entries {
        if field(found, "branch") == field(entry, "branch") && field(found, "state") == "running" {
            pyjson::set(found, "state", pyjson::text(state));
            pyjson::set(
                found,
                "detail",
                pyjson::text(&detail.chars().take(120).collect::<String>()),
            );
        }
    }

    save(&at.file, &entries)
}

/// Pre-flight then merge one entry; returns (state, detail).
fn attempt(entry: &Json, current: &str, work: &std::path::Path) -> Result<(String, String)> {
    let branch = field(entry, "branch");
    git(&["fetch", "--quiet", "origin", &branch, current])?;
    let text = match entry
        .get("message")
        .as_str()
        .filter(|text| !text.is_empty())
    {
        Some(text) => text.to_string(),
        None => preflight::squash_message(&branch, current)?,
    };
    let found = preflight::problems(&branch, current, &text, work);

    if !found.is_empty() {
        return Ok((
            "failed".to_string(),
            format!("preflight: {}", found.join("; ")),
        ));
    }

    let file = std::env::temp_dir().join(format!("stilra-merge-{}.txt", std::process::id()));
    fs::write(&file, &text).map_err(|error| error.to_string())?;
    let mut command = Command::new(std::env::current_exe().map_err(|error| error.to_string())?);
    command.arg0(merge_name());
    command
        .args([
            "merge",
            &branch,
            "--tag",
            &field(entry, "tag"),
            "--message-file",
        ])
        .arg(&file);

    if !field(entry, "note").is_empty() {
        command.args(["--note", &field(entry, "note")]);
    }

    for skip in entry.get("skip").items().iter().filter_map(Json::as_str) {
        command.args(["--skip", skip]);
    }

    let done = command
        .current_dir(repo::root())
        .output()
        .map_err(|error| error.to_string())?;
    let _ = fs::remove_file(&file);
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&done.stdout),
        String::from_utf8_lossy(&done.stderr)
    );
    let last = combined
        .trim()
        .lines()
        .last()
        .unwrap_or("no output")
        .to_string();

    Ok((
        if done.status.success() {
            "merged"
        } else {
            "failed"
        }
        .to_string(),
        last,
    ))
}

/// Drop the runner lock under `qlock` when nothing is pending (no entry can strand).
fn release_if_idle(at: &Paths, runner: File) -> Result<Option<File>> {
    let _guard = locked(&at.qlock)?;

    if load(&at.file)
        .iter()
        .any(|e| field(e, "state") == "pending")
    {
        return Ok(Some(runner));
    }

    drop(runner);

    Ok(None)
}

/// Run pending entries FIFO while holding the runner lock; false when a runner is active.
pub fn drain() -> Result<bool> {
    let at = paths()?;
    let mut runner = open_lock(&at.runner)?;

    if runner.try_lock().is_err() {
        return Ok(false);
    }

    {
        let _guard = locked(&at.qlock)?;
        let mut entries = load(&at.file);

        for entry in &mut entries {
            if field(entry, "state") == "running" {
                pyjson::set(entry, "state", pyjson::text("pending")); // left by a dead runner
            }
        }

        save(&at.file, &entries)?;
    }

    let current = git(&["branch", "--show-current"])?;

    loop {
        let Some(entry) = claim(&at)? else {
            match release_if_idle(&at, runner)? {
                None => return Ok(true),
                Some(kept) => runner = kept,
            }

            continue;
        };

        let started = Instant::now();
        let work = merge::open_work(&git(&["rev-parse", "HEAD"])?, false)?;
        let (state, detail) = attempt(&entry, &current, &work)?;
        finish(&at, &entry, &state, &detail)?;
        println!(
            "{} {state} ({}s): {detail}",
            field(&entry, "tag"),
            started.elapsed().as_secs()
        );
    }
}

/// `merge --queue`: append, then drain unless another runner already does.
pub fn run(
    branches: &[String],
    tags: &[String],
    note: &str,
    message: Option<&str>,
    skips: &[String],
) -> Result<()> {
    enqueue(branches, tags, note, message, skips)?;

    if !drain()? {
        println!("queued behind the active runner");
        println!("{}", status_lines()?.join("\n"));
    }

    Ok(())
}
