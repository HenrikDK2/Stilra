//! Git half of the token guard: refuse git listings whose real output is large.
//!
//! Instead of guessing from the command text, the guard runs the read-only git command itself
//! (capped at 8 KiB) and refuses only when the output really does not fit.

use super::io::briefed;
use super::token_common::{measured_output, sink_after, small_enough};
use crate::common::regex::Regex;
use crate::common::shlex;
use std::path::{Path, PathBuf};

const GLOBAL_WITH_VALUE: [&str; 6] = [
    "-C",
    "-c",
    "--git-dir",
    "--work-tree",
    "--namespace",
    "--config-env",
];
/// Flags that make `git branch` list every branch; a pattern or action word bounds it.
const BRANCH_LIST_FLAGS: [&str; 9] = [
    "-a",
    "-r",
    "-v",
    "-vv",
    "-av",
    "-rv",
    "--all",
    "--remotes",
    "--verbose",
];
/// Options that run external programs or write files: never executed while measuring.
const UNSAFE: [&str; 5] = [
    "--output",
    "--ext-diff",
    "--textconv",
    "--open-files-in-pager",
    "--exec",
];
const SEGMENT: &str = r"(?:^|[;&|(\n]|\bthen\b|\bdo\b)\s*git\s+([^;&|<>\n)]*)";

/// Blank commit and tag messages so words inside them are not read as git commands.
pub fn without_messages(command: &str) -> String {
    let message = Regex::new(
        r#"(?:-m|--message)(?:=|\s+)(?:"(?:[^"\\]|\\.)*"|'[^']*')"#,
        "s",
    );

    message.sub(command, |_| "-m ''".to_string())
}

/// (git -C directory offset, [subcommand, args...]) of one git invocation.
fn parse(segment: &str) -> Option<(PathBuf, Vec<String>)> {
    let mut words = shlex::split(segment, true)?.into_iter().peekable();
    let mut directory = PathBuf::from(".");

    while let Some(option) = words.next_if(|w| w.starts_with('-')) {
        if GLOBAL_WITH_VALUE.contains(&option.as_str()) {
            let value = words.next()?;

            if option == "-C" {
                directory = directory.join(value);
            }
        }
    }

    let rest: Vec<String> = words.collect();

    (!rest.is_empty()).then_some((directory, rest))
}

/// True when the command names paths, a count or a summary mode (no measuring needed).
fn is_bounded(subcommand: &str, args: &[String], directory: &Path) -> bool {
    let separator = args.iter().position(|a| a == "--").unwrap_or(args.len());

    if args.len() > separator + 1 {
        return true;
    }

    let options = &args[..separator];
    let log_bound = Regex::new(r"--since|--after|--grep|--author|-S|-G|-L|--|.*\.\..*", "");

    if subcommand == "log"
        && options
            .iter()
            .any(|w| log_bound.full_match(w.split('=').next().unwrap_or("")))
    {
        return true;
    }

    let summaries = [
        "--stat",
        "--name-only",
        "--name-status",
        "--shortstat",
        "--numstat",
    ];
    let count = Regex::new(r"-(?:n\d*|\d+)|--max-count(?:=\d+)?", "");
    let revpath = Regex::new(r"[^-:\s][^:]*:.+", "");

    options.iter().any(|word| {
        summaries.contains(&word.split('=').next().unwrap_or(""))
            || count.full_match(word)
            || (!word.starts_with('-') && directory.join(word).exists())
            || (subcommand == "show" && revpath.match_at(word, 0).is_some())
    })
}

/// The exact bounded replacement for a refused git command.
fn advice(subcommand: &str, args: &[String]) -> String {
    let flags: Vec<String> = args
        .iter()
        .filter(|w| w.starts_with('-') && *w != "-p" && *w != "--patch")
        .cloned()
        .collect();
    let with = |extra: &[&str], flags: &[String]| {
        let mut words: Vec<String> = ["git"].iter().map(ToString::to_string).collect();
        words.extend(extra.iter().map(ToString::to_string));
        words.extend_from_slice(flags);

        shlex::join(&words)
    };

    let shown = with(&[subcommand], &flags);

    match subcommand {
        "diff" => format!("`{shown} --stat`, then `{shown} -- PATH` or `just review PATH`"),
        "show" => {
            format!("`{shown} --stat REV`, then `git show REV:PATH` or `git show REV -- PATH`")
        }
        "log" => {
            let kept: Vec<String> = flags.into_iter().filter(|w| w != "--oneline").collect();
            let mut head = vec!["--oneline".to_string()];
            head.extend(kept);

            format!("`{} -20` or `git log A..B`", with(&["log"], &head))
        }
        "worktree" => "`git worktree list | rg NAME` or `git worktree list | head -20`".into(),
        _ => "`git branch --list 'PATTERN*'` or `git branch --show-current`".into(),
    }
}

/// Briefed workers commit named paths (`git commit -- <paths>`), never the whole index.
pub fn commit_refusal(command: &str, cwd: &Path) -> Option<String> {
    let command = without_messages(command);

    for found in Regex::new(SEGMENT, "").find_all(&command) {
        let Some((_, words)) = parse(found.group(&command, 1)?) else {
            continue;
        };

        if words[0] != "commit" {
            continue;
        }

        let args = &words[1..];
        let paths = args
            .iter()
            .position(|a| a == "--")
            .map_or(0, |i| args.len() - i - 1);
        let exempt = ["--amend", "--allow-empty", "--no-edit"];

        if paths > 0 || args.iter().any(|a| exempt.contains(&a.as_str())) || !briefed(cwd) {
            continue;
        }

        return Some("commit named paths: `git commit -m MSG -- <paths>` (worker.md)".into());
    }

    None
}

/// The read-only argv to measure for a git command, or None to skip it.
fn measurable(subcommand: &str, args: &[String]) -> Option<Vec<String>> {
    if args.iter().any(|w| UNSAFE.iter().any(|u| w.starts_with(u))) {
        return None;
    }

    let own = |words: &[&str]| words.iter().map(ToString::to_string).collect::<Vec<_>>();

    let mut measure = match subcommand {
        "diff" | "show" | "log" => {
            own(&["--no-pager", subcommand, "--no-ext-diff", "--no-textconv"])
        }
        "worktree" if args.first().is_some_and(|a| a == "list") => {
            return Some(own(&["worktree", "list"]));
        }
        "branch" if args.iter().all(|a| BRANCH_LIST_FLAGS.contains(&a.as_str())) => {
            own(&["--no-pager", "branch"])
        }
        _ => return None,
    };

    measure.extend_from_slice(args);

    Some(measure)
}

/// A block reason when a git or file listing in `command` really is too large.
pub fn refusal(command: &str, cwd: &Path) -> Option<String> {
    let command = without_messages(command);

    for found in Regex::new(SEGMENT, "").find_all(&command) {
        if sink_after(&command, found.end()) {
            continue;
        }

        let Some((offset, words)) = parse(found.group(&command, 1)?) else {
            continue;
        };

        let (subcommand, args) = (&words[0], &words[1..]);
        let directory = cwd.join(offset);
        let Some(listing) = measurable(subcommand, args) else {
            continue;
        };

        if matches!(subcommand.as_str(), "diff" | "show" | "log")
            && is_bounded(subcommand, args, &directory)
        {
            continue;
        }

        let mut full = vec![
            "git".to_string(),
            "-C".into(),
            directory.display().to_string(),
        ];
        full.extend(listing);

        if small_enough(measured_output(&full, cwd)) {
            continue;
        }

        return Some(format!(
            "`git {subcommand}` prints over 8 KiB here. Allowed instead: {}; or add `# allow-read` \
             when the full output is needed",
            advice(subcommand, args)
        ));
    }

    bare_list_refusal(&command, cwd)
}

fn bare_list_refusal(command: &str, cwd: &Path) -> Option<String> {
    let lists: [(&str, &[&str], &str); 3] = [
        (
            "git\\s+ls-files",
            &["git", "ls-files"],
            "`git ls-files | rg PATTERN` or `git ls-files -- DIR`",
        ),
        (
            "rg\\s+--files",
            &["rg", "--files"],
            "`rg --files -g 'GLOB'` or `rg --files DIR | head -50`",
        ),
        (
            r"find\s+\.",
            &["find", "."],
            "`find DIR -name 'GLOB'` or `rg --files -g 'GLOB'`",
        ),
    ];

    for (pattern, argv, advice) in lists {
        let regex = Regex::new(
            &format!(r"(?:^|[;&|\n])\s*{pattern}(?=\s*(?:[;&|\n>]|$))"),
            "",
        );
        let words: Vec<String> = argv.iter().map(ToString::to_string).collect();

        for found in regex.find_all(command) {
            if sink_after(command, found.end()) || small_enough(measured_output(&words, cwd)) {
                continue;
            }

            return Some(format!(
                "`{}` lists over 8 KiB here. Allowed instead: {advice}; or add `# allow-read` when \
                 the full list is needed",
                argv.join(" ")
            ));
        }
    }

    None
}
