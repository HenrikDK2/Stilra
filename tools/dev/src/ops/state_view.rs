//! The `state` command: get, set, fact, query, check and the deterministic tier-0 view.

use super::args::Args;
use super::store::{Store, TERMINAL};
use super::{pyjson, util};
use crate::common::{Result, finish, json::Json, repo};
use std::fs;
use std::process::ExitCode;

fn str_field(task: &Json, key: &str) -> String {
    pyjson::text_of(task.get(key))
}

fn status_of(tasks: &Json, tid: &str) -> String {
    pyjson::member(tasks, tid)
        .map(|task| str_field(task, "status"))
        .unwrap_or_default()
}

fn sorted_keys(table: &Json) -> Vec<String> {
    let mut keys: Vec<String> = table.fields().iter().map(|(key, _)| key.clone()).collect();
    keys.sort();

    keys
}

/// A planned task whose dependencies are all merged.
pub fn ready(tasks: &Json, tid: &str) -> bool {
    let task = tasks.get(tid);

    str_field(task, "status") == "planned"
        && task
            .get("deps")
            .items()
            .iter()
            .all(|dep| status_of(tasks, dep.as_str().unwrap_or("")) == "merged")
}

pub fn task_line(tid: &str, task: &Json) -> String {
    let branch = task.get("branch").as_str().unwrap_or("-");
    let sha: String = task
        .get("sha")
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("-")
        .chars()
        .take(8)
        .collect();
    let mut parts = vec![
        tid.to_string(),
        str_field(task, "status"),
        branch.to_string(),
        sha,
    ];
    let deps: Vec<&str> = task
        .get("deps")
        .items()
        .iter()
        .filter_map(Json::as_str)
        .collect();

    if !deps.is_empty() {
        parts.push(format!("deps={}", deps.join(",")));
    }

    for (key, label) in [("owner", "owner="), ("note", "")] {
        if let Some(text) = task.get(key).as_str().filter(|s| !s.is_empty()) {
            parts.push(format!("{label}{text}"));
        }
    }

    format!("- {}", parts.join(" "))
}

pub fn live_ids(tasks: &Json) -> Vec<String> {
    let live = |tid: &String| !TERMINAL.contains(&status_of(tasks, tid).as_str());

    sorted_keys(tasks).into_iter().filter(live).collect()
}

/// Tier-0 index: live tasks, decisions, stale facts and a fact count. Deterministic.
pub fn view(tasks: &Json, facts: &Json) -> String {
    let live = live_ids(tasks);
    let done: Vec<String> = sorted_keys(tasks)
        .into_iter()
        .filter(|t| !live.contains(t))
        .collect();
    let mut lines = vec!["## Tasks".to_string()];
    lines.extend(live.iter().map(|tid| task_line(tid, tasks.get(tid))));

    if !done.is_empty() {
        lines.push(format!("- closed: {}", done.join(" ")));
    }

    let valid = |fact: &Json| fact.get("valid").as_bool() == Some(true);
    lines.extend(["".to_string(), "## Decisions".to_string()]);

    for key in sorted_keys(facts) {
        let fact = facts.get(&key);

        if str_field(fact, "kind") == "decision" && valid(fact) {
            lines.push(format!("- {key}: {}", str_field(fact, "text")));
        }
    }

    lines.extend([
        "".to_string(),
        "## Stale (cited file changed; re-verify)".to_string(),
    ]);
    lines.extend(
        sorted_keys(facts)
            .into_iter()
            .filter(|k| !valid(facts.get(k)))
            .map(|k| format!("- {k}")),
    );
    let count = facts
        .fields()
        .iter()
        .filter(|(_, f)| str_field(f, "kind") == "fact" && valid(f))
        .count();
    lines.extend([
        String::new(),
        format!("Facts: {count} (`scripts/dev/state get fact:KEY`, `state query`)"),
    ]);

    lines.join("\n") + "\n"
}

/// `text` with the body of `## section` replaced by `body` lines.
pub fn replace_section(text: &str, section: &str, body: &[String]) -> Result<String> {
    let lines: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
    let heading = format!("## {section}");
    let start = lines
        .iter()
        .position(|line| *line == heading)
        .ok_or("ValueError: section not in list")?
        + 1;
    let end = (start..lines.len())
        .find(|&i| lines[i].starts_with("## "))
        .unwrap_or(lines.len());
    let mut kept: Vec<String> = lines[..start].iter().map(ToString::to_string).collect();
    kept.extend(body.iter().cloned());

    if end < lines.len() {
        kept.push(String::new());
    }

    kept.extend(lines[end..].iter().map(ToString::to_string));

    Ok(kept.join("\n") + "\n")
}

/// The handoff `## Workers` body: one line per live task.
pub fn handoff_lines(tasks: &Json) -> Vec<String> {
    let lines: Vec<String> = live_ids(tasks)
        .iter()
        .map(|tid| task_line(tid, tasks.get(tid)))
        .collect();

    if lines.is_empty() {
        vec!["- none".to_string()]
    } else {
        lines
    }
}

fn run_args(args: &[String]) -> Result<String> {
    let Some((command, rest)) = args.split_first() else {
        return Err("usage: state {get,set,fact,query,check,view} ...".to_string());
    };

    let parsed = Args::parse(
        rest,
        &["--source", "--status"],
        &["--decision", "--ready", "--stale", "--handoff"],
    )?;
    let mut store = Store::open(repo::root(), util::now())?;

    let out = match command.as_str() {
        "get" => get(
            &store,
            parsed.positional.first().ok_or("get: KEY required")?,
        ),
        "set" => set(&mut store, &parsed.positional)?,
        "fact" => fact(&mut store, &parsed)?,
        "query" => query(&store, &parsed),
        "check" => format!("stale: {}", join_or(&store.check("HEAD"), "none")),
        "view" if parsed.flag("--handoff") => handoff(&store)?,
        "view" => view(&store.tasks, &store.facts)
            .trim_end_matches('\n')
            .to_string(),
        other => return Err(format!("invalid choice: {other:?}")),
    };

    store.commit()?;

    Ok(out)
}

fn join_or(items: &[String], fallback: &str) -> String {
    if items.is_empty() {
        fallback.to_string()
    } else {
        items.join(" ")
    }
}

fn get(store: &Store, key: &str) -> String {
    let (kind, _, name) = super::store::partition(key, ':');

    let table = if kind == "task" {
        &store.tasks
    } else {
        &store.facts
    };

    pyjson::dumps(
        pyjson::member(table, name).unwrap_or(&Json::Null),
        Some(1),
        true,
    )
}

fn set(store: &mut Store, positional: &[String]) -> Result<String> {
    let [tid, pairs @ ..] = positional else {
        return Err("set: ID FIELD=VALUE... required".to_string());
    };

    if pairs.is_empty() {
        return Err("set: ID FIELD=VALUE... required".to_string());
    }

    let mut fields = Vec::new();

    for pair in pairs {
        let (key, separator, value) = super::store::partition(pair, '=');

        if separator.is_empty() {
            return Err(format!("expected field=value, got {pair:?}"));
        }

        fields.push((key.to_string(), pyjson::text(value)));
    }

    let changed = store.set_task(tid, "lead", &fields)?;

    Ok(format!(
        "{tid}: {}",
        if changed.is_empty() {
            "unchanged".to_string()
        } else {
            changed.join(",")
        }
    ))
}

fn fact(store: &mut Store, parsed: &Args) -> Result<String> {
    let [key, text] = parsed.positional.as_slice() else {
        return Err("fact: KEY TEXT required".to_string());
    };

    let found = store.set_fact(
        key,
        text,
        parsed.value("--source"),
        parsed.flag("--decision"),
    )?;

    Ok(format!(
        "{key} v{}",
        found.get("version").as_f64().unwrap_or(0.0)
    ))
}

fn query(store: &Store, parsed: &Args) -> String {
    let status = parsed.value("--status");
    let mut rows: Vec<String> = sorted_keys(&store.tasks)
        .iter()
        .filter(|tid| status.is_none_or(|s| status_of(&store.tasks, tid) == s))
        .filter(|tid| !parsed.flag("--ready") || ready(&store.tasks, tid))
        .map(|tid| task_line(tid, store.tasks.get(tid)))
        .collect();

    if parsed.flag("--stale") {
        rows.extend(
            sorted_keys(&store.facts)
                .into_iter()
                .filter(|k| store.facts.get(k).get("valid").as_bool() != Some(true)),
        );
    }

    rows.join("\n")
}

fn handoff(store: &Store) -> Result<String> {
    let path = store.root.join(".agents/lead-handoff.md");
    let text = fs::read_to_string(&path).map_err(|error| error.to_string())?;
    let body = handoff_lines(&store.tasks);
    fs::write(&path, replace_section(&text, "Workers", &body)?)
        .map_err(|error| error.to_string())?;

    Ok("handoff ## Workers regenerated".to_string())
}

/// `state view --handoff`, for `lead-event --sync`.
pub fn regenerate_handoff() -> Result<()> {
    let store = Store::open(repo::root(), util::now())?;
    handoff(&store)?;

    store.commit()
}

pub fn run(args: &[String]) -> ExitCode {
    finish(run_args(args).map(|out| {
        if !out.is_empty() {
            println!("{out}");
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_is_byte_stable_and_independent_of_file_order() {
        let a = concat!(
            r#"{"B":{"status":"running","branch":"worker/b","deps":["A"]},"#,
            r#""A":{"status":"merged","deps":[]}}"#
        );
        let b = concat!(
            r#"{"A":{"status":"merged","deps":[]},"#,
            r#""B":{"deps":["A"],"branch":"worker/b","status":"running"}}"#
        );
        let facts = concat!(
            r#"{"k":{"kind":"decision","valid":true,"text":"t"},"#,
            r#""s":{"kind":"fact","valid":false,"text":"x"}}"#
        );
        let facts = Json::parse(facts).unwrap();
        let (first, second) = (Json::parse(a).unwrap(), Json::parse(b).unwrap());

        assert_eq!(view(&first, &facts), view(&second, &facts));
        assert_eq!(
            view(&first, &facts),
            "## Tasks\n- B running worker/b - deps=A\n- closed: A\n\n## Decisions\n- k: t\n\n\
            ## Stale (cited file changed; re-verify)\n- s\n\n\
            Facts: 0 (`scripts/dev/state get fact:KEY`, `state query`)\n"
        );
        assert!(!ready(&first, "B") && handoff_lines(&Json::Obj(vec![])) == ["- none"]);
    }

    #[test]
    fn replace_section_keeps_the_rest_of_the_handoff() {
        let text = "# H\n\n## Workers\n- old\n\n## Next\n- n\n";
        let body = vec!["- new".to_string()];

        assert_eq!(
            replace_section(text, "Workers", &body).unwrap(),
            "# H\n\n## Workers\n- new\n\n## Next\n- n\n"
        );
    }
}
