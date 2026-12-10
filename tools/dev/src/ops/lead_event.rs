//! `lead-event ["line" | --file F|-] [--commit [--section NAME] [--no-push]]` and `--sync`.
//! Default: one timestamped line in the untracked journal. `--commit`: also append `- line` to
//! `## NAME` (default Workers) of `.agents/lead-handoff.md`, commit only that file and push.

use super::args::Args;
use super::lead_git::{git, quiet};
use super::{journal, state_view};
use crate::common::{Result, finish, repo};
use std::fs;
use std::io::Read;
use std::process::{Command, ExitCode};

const HANDOFF: &str = ".agents/lead-handoff.md";

/// `text` with `- line` appended to the end of `## section`.
pub fn insert(text: &str, section: &str, line: &str) -> Result<String> {
    let mut lines: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
    let heading = format!("## {section}");
    let start = lines
        .iter()
        .position(|l| *l == heading)
        .ok_or_else(|| format!("no `{heading}` section in {HANDOFF}"))?
        + 1;
    let mut end = (start..lines.len())
        .find(|&i| lines[i].starts_with("## "))
        .unwrap_or(lines.len());

    while end > start && lines[end - 1].trim().is_empty() {
        end -= 1;
    }

    let entry = format!("- {line}");
    lines.insert(end, &entry);

    Ok(lines.join("\n") + "\n")
}

/// Context-budget problems, from the `check-budget` command's own output.
fn budget_warnings() -> Vec<String> {
    let Ok(exe) = std::env::current_exe() else {
        return Vec::new();
    };

    let Ok(done) = Command::new(exe)
        .arg("check-budget")
        .current_dir(repo::root())
        .output()
    else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&done.stderr);

    text.lines()
        .map(|l| l.strip_prefix("context-budget: ").unwrap_or(l).to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

fn record(section: &str, line: &str, push: bool) -> Result<String> {
    let path = repo::root().join(HANDOFF);
    let text = fs::read_to_string(&path).map_err(|error| error.to_string())?;
    fs::write(&path, insert(&text, section, line)?).map_err(|error| error.to_string())?;
    let subject: String = line.chars().take(60).collect();
    git(&[
        "commit",
        "-q",
        "-m",
        &format!("lead: {subject}"),
        "--",
        HANDOFF,
    ])?;

    if push {
        git(&["push", "-q", "origin", "HEAD"])?;
    }

    git(&["rev-parse", "--short", "HEAD"])
}

/// `--sync`: regenerate `## Workers` from the state store; commit and push only the handoff.
fn sync(push: bool) -> Result<()> {
    state_view::regenerate_handoff()?;

    if quiet(repo::root(), &["status", "--porcelain", "--", HANDOFF]).is_empty() {
        println!("handoff unchanged");

        return Ok(());
    }

    git(&[
        "commit",
        "-q",
        "-m",
        "lead: sync Workers from state",
        "--",
        HANDOFF,
    ])?;

    if push {
        git(&["push", "-q", "origin", "HEAD"])?;
    }

    println!("handoff {}", git(&["rev-parse", "--short", "HEAD"])?);

    Ok(())
}

fn event(args: &[String]) -> Result<()> {
    let parsed = Args::parse(args, &["--file", "--section"], &["--commit", "--no-push"])?;
    let mut line = parsed.positional.first().cloned().unwrap_or_default();

    if let Some(file) = parsed.value("--file").filter(|file| !file.is_empty()) {
        let mut text = String::new();

        if file == "-" {
            std::io::stdin()
                .read_to_string(&mut text)
                .map_err(|error| error.to_string())?;
        } else {
            text = fs::read_to_string(file).map_err(|error| format!("{file}: {error}"))?;
        }

        line = text.trim().to_string();
    }

    if line.is_empty() {
        return Err("no text: pass a line or --file F|-".to_string());
    }

    if !(parsed.flag("--commit") || parsed.value("--section").is_some()) {
        journal::append(repo::root(), &line, None)?;
        println!("journal +1");

        return Ok(());
    }

    let section = parsed.value("--section").unwrap_or("Workers");
    let push = !parsed.flag("--no-push");
    let collapsed = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let sha = record(section, &collapsed, push)?;
    journal::append(repo::root(), &format!("handoff {sha}: {line}"), None)?;
    println!("handoff {sha}{}", if push { "" } else { " (not pushed)" });

    for problem in budget_warnings() {
        println!("WARN {problem}: prune now");
    }

    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    if args.iter().any(|arg| arg == "--sync") {
        return finish(sync(!args.iter().any(|arg| arg == "--no-push")));
    }

    finish(event(args))
}

#[cfg(test)]
mod tests {
    use super::insert;

    #[test]
    fn appends_at_the_end_of_the_named_section() {
        let text = "# H\n\n## Workers\n- a\n\n## Next\n- n\n";

        assert_eq!(
            insert(text, "Workers", "b").unwrap(),
            "# H\n\n## Workers\n- a\n- b\n\n## Next\n- n\n"
        );
        assert!(insert(text, "Nope", "b").is_err());
    }
}
