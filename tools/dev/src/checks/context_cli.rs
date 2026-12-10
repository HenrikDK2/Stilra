//! `task-context` subcommands: check, list, search, show, gates. Errors exit 2.

use super::context::{KINDS, parse_unique, read_index};
use super::context_search::search;
use super::context_show::{location, manifest_text, render};
use crate::common::json::Json;
use crate::common::{Result, repo};
use std::collections::HashMap;
use std::io::Write as _;
use std::process::ExitCode;

const GATES: &[(&str, &[&str])] = &[
    (
        "defect",
        &["coding.issue-review", "verification.regressions"],
    ),
    (
        "security",
        &["coding.issue-review", "verification.regressions"],
    ),
    ("rendering", &["verification.regressions"]),
    ("input", &["verification.regressions"]),
    (
        "visual",
        &["verification.regressions", "design.evidence", "lead.review"],
    ),
    (
        "preferences",
        &["coding.preferences", "verification.regressions"],
    ),
    (
        "performance",
        &["performance.measurement", "profiling.commands"],
    ),
    ("guest", &["verification.regressions", "journey.guest"]),
    ("session", &["verification.regressions", "journey.guest"]),
    ("docs", &["docs.verification"]),
];

struct Options {
    positional: Vec<String>,
    kind: Option<String>,
    limit: usize,
    offset: usize,
    known: Option<String>,
    write_manifest: Option<String>,
}

fn options(args: &[String]) -> Result<Options> {
    let mut found = Options {
        positional: Vec::new(),
        kind: None,
        limit: 12,
        offset: 0,
        known: None,
        write_manifest: None,
    };

    let mut rest = args.iter();

    while let Some(arg) = rest.next() {
        let mut value = |name: &str| {
            rest.next()
                .cloned()
                .ok_or_else(|| format!("{name} needs a value"))
        };

        match arg.as_str() {
            "--kind" => found.kind = Some(value("--kind")?),
            "--limit" => {
                found.limit = value("--limit")?
                    .parse()
                    .map_err(|_| "limit must be 1..100 and offset >= 0".to_string())?
            }
            "--offset" => {
                found.offset = value("--offset")?
                    .parse()
                    .map_err(|_| "limit must be 1..100 and offset >= 0".to_string())?
            }
            "--known" => found.known = Some(value("--known")?),
            "--write-manifest" => found.write_manifest = Some(value("--write-manifest")?),
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            _ => found.positional.push(arg.clone()),
        }
    }

    if found
        .kind
        .as_deref()
        .is_some_and(|kind| !KINDS.contains(&kind))
    {
        return Err("invalid --kind".to_string());
    }

    Ok(found)
}

fn known_manifest(path: &str) -> Result<HashMap<String, String>> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let raw = parse_unique(&text)?;

    if raw.get("version").as_f64() != Some(1.0) || !matches!(raw.get("contracts"), Json::Obj(_)) {
        return Err("invalid manifest".to_string());
    }

    Ok(raw
        .get("contracts")
        .fields()
        .iter()
        .filter_map(|(id, hash)| Some((id.clone(), hash.as_str()?.to_string())))
        .collect())
}

fn execute(args: &[String]) -> Result<()> {
    let Some((command, rest)) = args.split_first() else {
        return Err("usage: task-context check|list|search|show|gates".to_string());
    };

    let opts = options(rest)?;
    let root = repo::root();
    let index = read_index(root)?;

    match command.as_str() {
        "check" => println!("Context index valid: {} contracts", index.order.len()),
        "list" => {
            for (id, entry) in index
                .iter()
                .filter(|(_, e)| opts.kind.as_deref().is_none_or(|k| k == e.kind))
            {
                println!("{id} | {} | {}", entry.kind, location(entry));
            }
        }
        "search" => {
            let query = opts.positional.first().ok_or("search needs a query")?;

            if !(1..=100).contains(&opts.limit) {
                return Err("limit must be 1..100 and offset >= 0".to_string());
            }

            let results = search(root, &index, query, opts.kind.as_deref())?;

            let first = if opts.offset < results.len() {
                opts.offset + 1
            } else {
                0
            };
            let last = results.len().min(opts.offset + opts.limit);

            println!(
                "{} matches; pointers only. Showing {first}–{last}.",
                results.len()
            );
            println!(
                "{}",
                results
                    .iter()
                    .skip(opts.offset)
                    .take(opts.limit)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n")
            );

            if results.is_empty() {
                println!("Use broader terms or existing lookup tools; absence is not evidence.");
            }
        }
        "gates" => {
            let mut ids = vec!["verification.gates".to_string()];

            for change in &opts.positional {
                let (_, gates) = GATES
                    .iter()
                    .find(|(name, _)| name == change)
                    .ok_or_else(|| format!("invalid change type: {change}"))?;

                for gate in *gates {
                    if !ids.iter().any(|id| id == gate) {
                        ids.push((*gate).to_string());
                    }
                }
            }

            println!("Advisory only: retain exact assigned gates and role/owner authority.");
            print!("{}", render(&index, &ids, &HashMap::new())?.0);
        }
        "show" => {
            if opts.positional.is_empty() {
                return Err("show needs contract ids".to_string());
            }

            let known = opts
                .known
                .as_deref()
                .map(known_manifest)
                .transpose()?
                .unwrap_or_default();
            let (text, manifest) = render(&index, &opts.positional, &known)?;

            print!("{text}");

            if let Some(path) = &opts.write_manifest {
                let mut file = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
                    .map_err(|e| format!("{path}: {e}"))?;

                file.write_all(manifest_text(&manifest).as_bytes())
                    .map_err(|e| format!("{path}: {e}"))?;
            }
        }
        other => return Err(format!("unknown command {other}")),
    }

    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    match execute(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("task-context: {message}");

            ExitCode::from(2)
        }
    }
}
