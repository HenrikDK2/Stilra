//! `merge BRANCH... [--tag TAG...] [--note TEXT] [--message-file F] [--skip STAGE]...
//! [--in-place]`,
//! `merge --queue ...`, `merge --status`: squash-merge worker branches, gate, push, record.

use super::lead_git::git;
use super::merge::{commit, gate, squash, verdict};
use super::{journal, merge_stack, preflight, queue};
use crate::common::{Result, repo};
use std::collections::BTreeMap;
use std::fs;
use std::process::ExitCode;

#[derive(Default)]
struct Options {
    branches: Vec<String>,
    queue: bool,
    status: bool,
    in_place: bool,
    tags: Vec<String>,
    note: String,
    message_file: Option<String>,
    skips: Vec<String>,
}

fn parse(args: &[String]) -> Result<Options> {
    let mut options = Options::default();
    let mut index = 0;

    while index < args.len() {
        let arg = args[index].as_str();
        index += 1;
        let mut take = |name: &str| -> Result<String> {
            index += 1;

            args.get(index - 1)
                .cloned()
                .ok_or_else(|| format!("argument {name}: expected one argument"))
        };

        match arg {
            "--queue" => options.queue = true,
            "--status" => options.status = true,
            "--in-place" => options.in_place = true,
            "--note" => options.note = take(arg)?,
            "--message-file" => options.message_file = Some(take(arg)?),
            "--skip" => {
                let stage = take(arg)?;

                if !["lint", "tests", "journey"].contains(&stage.as_str()) {
                    return Err(format!(
                        "argument --skip: invalid choice: {stage:?} \
                         (choose from 'lint', 'tests', 'journey')"
                    ));
                }

                options.skips.push(stage);
            }
            "--tag" => {
                options.tags.push(take(arg)?);

                while args.get(index).is_some_and(|next| !next.starts_with("--")) {
                    options.tags.push(args[index].clone());
                    index += 1;
                }
            }
            flag if flag.starts_with("--") => {
                return Err(format!("unrecognized arguments: {flag}"));
            }
            branch => options
                .branches
                .push(branch.strip_prefix("origin/").unwrap_or(branch).to_string()),
        }
    }

    Ok(options)
}

fn read_message(path: &str) -> Result<String> {
    fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))
}

fn merge_in_place(options: &Options, current: &str, text: &str) -> Result<()> {
    let root = repo::root();
    let branch = &options.branches[0];

    if let Some(reason) = squash(root, branch)? {
        return Err(format!("{branch}: {reason}"));
    }

    if git(&["diff", "--cached", "--name-only"])?.is_empty() {
        return Err(format!("{branch}: nothing to merge (already in {current})"));
    }

    // In place the gate sees the staged squash (a commit on the lead branch would diff main
    // against itself).
    let (code, output) = gate(root, &options.skips)?;
    let (passes, report) = verdict(code, &output);
    println!("{}", report.join("\n"));

    if !passes {
        return Err(format!(
            "{branch}: gate FAILED; nothing committed or pushed; squash staged in the lead tree"
        ));
    }

    commit(root, text)?;
    let sha = git(&["rev-parse", "--short", "HEAD"])?;
    let tag = options
        .tags
        .first()
        .cloned()
        .unwrap_or_else(|| branch.rsplit('/').next().unwrap_or(branch).to_string());
    let subject: String = text.lines().next().unwrap_or("").chars().take(70).collect();

    let note = if options.note.is_empty() {
        String::new()
    } else {
        format!("; {}", options.note)
    };
    journal::merged(
        root,
        &tag,
        &format!("{tag} MERGED {sha} ({subject}); gate ok{note}"),
    )?;
    git(&["push", "-q", "origin", "HEAD"])?;
    println!("merged {sha}, journaled, pushed {current}");

    Ok(())
}

fn execute(options: &Options) -> Result<()> {
    if options.status {
        println!("{}", queue::status_lines()?.join("\n"));

        return Ok(());
    }

    if options.queue {
        if options.message_file.is_some() && options.branches.len() > 1 {
            return Err("several branches: no --message-file".to_string());
        }

        let message = options
            .message_file
            .as_deref()
            .map(read_message)
            .transpose()?;

        return queue::run(
            &options.branches,
            &options.tags,
            &options.note,
            message.as_deref(),
            &options.skips,
        );
    }

    let count = options.branches.len();

    if !options.tags.is_empty() && options.tags.len() != count {
        return Err(format!(
            "{count} branches, {} tags: pass one --tag per branch, in order \
             (`BRANCH_A BRANCH_B --tag TAG_A TAG_B`), or none",
            options.tags.len()
        ));
    }

    if count > 1 && (options.in_place || options.message_file.is_some()) {
        return Err("several branches: no --in-place or --message-file".to_string());
    }

    if !git(&["status", "--porcelain", "--untracked-files=no"])?.is_empty() {
        return Err("tracked changes present; commit or stash first".to_string());
    }

    let current = git(&["branch", "--show-current"])?;

    for name in options.branches.iter().chain([&current]) {
        git(&["fetch", "--quiet", "origin", name])?;
    }

    if git(&["rev-list", "--count", &format!("HEAD..origin/{current}")])? != "0" {
        return Err(format!("{current} is behind origin/{current}; pull first"));
    }

    let mut texts = BTreeMap::new();

    for branch in &options.branches {
        let text = match &options.message_file {
            Some(path) => read_message(path)?,
            None => preflight::squash_message(branch, &current)?,
        };

        texts.insert(branch.clone(), text);
    }

    let base = git(&["rev-parse", "HEAD"])?;

    if options.in_place {
        return merge_in_place(options, &current, &texts[&options.branches[0]]);
    }

    let tags: BTreeMap<String, String> = options
        .branches
        .iter()
        .cloned()
        .zip(options.tags.iter().cloned())
        .collect();

    merge_stack::stack(
        &options.branches,
        &texts,
        &base,
        &options.skips,
        &tags,
        &options.note,
    )
}

pub fn run(args: &[String]) -> ExitCode {
    let options = match parse(args) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("merge: error: {message}");

            return ExitCode::from(2);
        }
    };

    if options.branches.is_empty() && !options.status {
        eprintln!("merge: error: BRANCH required (or --status)");

        return ExitCode::from(2);
    }

    crate::common::finish(execute(&options))
}
