//! Measure the staged review and preview its optional development log trailers.
//!
//! `stilra-dev review-size [--base REF] [--message-file FILE]` prints JSON: the staged Rust
//! changes against `REF` (default HEAD), split into production and tests, and the
//! `Development-Log` trailers of the commits since `REF` plus the proposed message.

use super::review_size_json::{Value, pretty};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

type Result<T> = std::result::Result<T, String>;

fn git(dir: &Path, args: &[&str], input: Option<&[u8]>) -> Result<Vec<u8>> {
    let mut child = Command::new("git")
        .args(args)
        .current_dir(dir)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|error| format!("git: {error}"))?;

    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        stdin
            .write_all(input)
            .map_err(|error| format!("git: {error}"))?;
    }

    let output = child
        .wait_with_output()
        .map_err(|error| format!("git: {error}"))?;

    if !output.status.success() {
        return Err(format!(
            "Command '{}' returned non-zero exit status {}.",
            ["git"]
                .into_iter()
                .chain(args.iter().copied())
                .collect::<Vec<_>>()
                .join(" "),
            output.status.code().unwrap_or(-1)
        ));
    }

    Ok(output.stdout)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim().to_string()
}

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Group {
    pub paths: u64,
    pub added: u64,
    pub deleted: u64,
}

#[derive(Default, Debug, PartialEq)]
pub struct Measure {
    pub components: BTreeSet<String>,
    pub all: Group,
    pub production: Group,
    pub tests: Group,
}

fn is_test(parts: &[&str]) -> bool {
    let name = parts.last().copied().unwrap_or("");

    parts.contains(&"tests") || name == "tests.rs" || name.ends_with("_tests.rs")
}

/// Count `git diff --numstat -z` records for Rust files.
pub fn measure(numstat: &[u8]) -> Result<Measure> {
    let mut found = Measure::default();
    let end = numstat
        .iter()
        .rposition(|byte| *byte != 0)
        .map_or(0, |at| at + 1);

    for record in numstat[..end].split(|byte| *byte == 0) {
        if !record.ends_with(b".rs") {
            continue;
        }

        let mut fields = record.splitn(3, |byte| *byte == b'\t');
        let (Some(added), Some(deleted), Some(raw)) = (fields.next(), fields.next(), fields.next())
        else {
            return Err(format!(
                "malformed numstat record {:?}",
                String::from_utf8_lossy(record)
            ));
        };
        let path = String::from_utf8_lossy(raw);

        if added == b"-" || deleted == b"-" {
            return Err(format!(
                "Git reports binary Rust input, cannot count lines for {:?}",
                path
            ));
        }

        let count = |bytes: &[u8]| {
            String::from_utf8_lossy(bytes)
                .parse::<u64>()
                .map_err(|_| format!("invalid line count in numstat for {path:?}"))
        };
        let (added, deleted) = (count(added)?, count(deleted)?);
        let parts: Vec<&str> = path
            .split('/')
            .filter(|part| !part.is_empty() && *part != ".")
            .collect();

        if parts.len() >= 3 && parts[0] == "packages" {
            found.components.insert(parts[1].to_string());
        }

        let side = if is_test(&parts) {
            &mut found.tests
        } else {
            &mut found.production
        };

        for group in [side, &mut found.all] {
            group.paths += 1;
            group.added += added;
            group.deleted += deleted;
        }
    }

    Ok(found)
}

fn group_value(group: Group) -> Value {
    Value::Obj(vec![
        ("paths", Value::Num(group.paths)),
        ("added", Value::Num(group.added)),
        ("deleted", Value::Num(group.deleted)),
    ])
}

pub struct Preview {
    pub base: String,
    pub measure: Measure,
    pub log: Vec<String>,
}

impl Preview {
    pub fn value(&self) -> Value {
        let components = self.measure.components.iter().cloned();

        Value::Obj(vec![
            ("base", Value::Str(self.base.clone())),
            (
                "package_components",
                Value::Arr(components.map(Value::Str).collect()),
            ),
            (
                "component_count",
                Value::Num(self.measure.components.len() as u64),
            ),
            (
                "rust",
                Value::Obj(vec![
                    ("all", group_value(self.measure.all)),
                    ("production", group_value(self.measure.production)),
                    ("tests", group_value(self.measure.tests)),
                ]),
            ),
            (
                "log_preview",
                Value::Arr(self.log.iter().cloned().map(Value::Str).collect()),
            ),
        ])
    }
}

/// Measure the index against `reference` (an ancestor of HEAD) inside the repository at `dir`.
pub fn preview(dir: &Path, reference: &str, proposed: Option<&[u8]>) -> Result<Preview> {
    let spec = format!("{reference}^{{commit}}");
    let base = text(&git(
        dir,
        &["rev-parse", "--verify", "--end-of-options", &spec],
        None,
    )?);

    if text(&git(dir, &["merge-base", "HEAD", &base], None)?) != base {
        return Err(format!("{reference} must be an ancestor of HEAD"));
    }

    let stats = git(
        dir,
        &[
            "diff",
            "--cached",
            "--numstat",
            "-z",
            "--no-ext-diff",
            "--no-renames",
            &base,
            "--",
        ],
        None,
    )?;
    let range = format!("{base}..HEAD");
    let rows = git(
        dir,
        &[
            "log",
            "--reverse",
            "--format=%(trailers:key=Development-Log,valueonly,unfold)",
            &range,
            "--",
        ],
        None,
    )?;
    let mut log: Vec<String> = String::from_utf8_lossy(&rows)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_string)
        .collect();

    if let Some(message) = proposed {
        let trailers = git(dir, &["interpret-trailers", "--parse"], Some(message))?;

        for line in String::from_utf8_lossy(&trailers).lines() {
            let (key, value) = line.split_once(':').unwrap_or((line, ""));

            if key.to_lowercase() == "development-log" && !value.trim().is_empty() {
                log.push(value.trim().to_string());
            }
        }
    }

    Ok(Preview {
        base,
        measure: measure(&stats)?,
        log,
    })
}

fn usage_error(message: &str) -> ExitCode {
    eprintln!("usage: stilra-dev review-size [--base REF] [--message-file FILE]");
    eprintln!("review-size: error: {message}");

    ExitCode::from(2)
}

pub fn run(args: &[String]) -> ExitCode {
    let (mut base, mut message_file) = ("HEAD".to_string(), None);
    let mut rest = args.iter();

    while let Some(arg) = rest.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value.to_string())),
            _ => (arg.as_str(), None),
        };

        if flag == "-h" || flag == "--help" {
            println!("usage: stilra-dev review-size [--base REF] [--message-file FILE]");
            println!("  --base REF           ancestor to compare with the index (default HEAD)");
            println!("  --message-file FILE  proposed commit message");

            return ExitCode::SUCCESS;
        }

        if flag != "--base" && flag != "--message-file" {
            return usage_error(&format!("unrecognized arguments: {arg}"));
        }

        let Some(value) = inline.or_else(|| rest.next().cloned()) else {
            return usage_error(&format!("argument {flag}: expected one argument"));
        };

        if flag == "--base" {
            base = value;
        } else {
            message_file = Some(value);
        }
    }

    let proposed = match message_file.map(std::fs::read).transpose() {
        Ok(bytes) => bytes,
        Err(error) => return usage_error(&error.to_string()),
    };

    match preview(Path::new("."), &base, proposed.as_deref()) {
        Ok(found) => {
            println!("{}", pretty(&found.value()));

            ExitCode::SUCCESS
        }
        Err(message) => usage_error(&message),
    }
}

#[cfg(test)]
mod tests;
