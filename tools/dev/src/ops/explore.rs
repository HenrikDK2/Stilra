//! `explore`: ripgrep hits with context, bounded to 8 KiB (port of explore.py).

use super::args::Args;
use crate::common::{Result, finish};
use std::process::{Command, ExitCode};

const LIMIT: usize = 8000;

fn rg(args: &[&str]) -> String {
    Command::new("rg")
        .args(args)
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default()
}

fn search(pattern: &str, paths: &[String], glob: Option<&str>) -> Vec<(String, u64)> {
    let mut command = vec!["-c", "--no-heading", "-e", pattern];

    if let Some(glob) = glob {
        command.extend(["--glob", glob]);
    }

    command.extend(paths.iter().map(String::as_str));
    let mut counts: Vec<(String, u64)> = rg(&command)
        .lines()
        .filter_map(|line| {
            let (name, count) = line.rsplit_once(':')?;

            (!name.is_empty()).then_some((name.to_string(), count.parse().ok()?))
        })
        .collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    counts
}

/// `NUMBER:text` (hit) or `NUMBER-text` (context) as (number, is_hit, text).
fn numbered(line: &str) -> Option<(&str, bool, &str)> {
    let end = line.find(|c: char| !c.is_ascii_digit())?;
    let mark = line[end..].chars().next()?;

    if end == 0 || !matches!(mark, ':' | '-') {
        return None;
    }

    Some((&line[..end], mark == ':', &line[end + 1..]))
}

fn block(path: &str, pattern: &str, ctx: usize, per_file: usize) -> String {
    let (ctx, per_file) = (ctx.to_string(), per_file.to_string());
    let output = rg(&[
        "-n",
        "-C",
        &ctx,
        "-m",
        &per_file,
        "--no-heading",
        "-e",
        pattern,
        path,
    ]);
    let mut lines = Vec::new();

    for line in output.lines() {
        if let Some((number, hit, text)) = numbered(line) {
            let clipped: String = text.chars().take(200).collect();
            lines.push(format!(
                "{number:>6}{} {clipped}",
                if hit { '*' } else { ' ' }
            ));
        } else if line == "--" {
            lines.push("   ...".to_string());
        }
    }

    lines.join("\n")
}

fn explore(args: &[String]) -> Result<()> {
    let parsed = Args::parse(args, &["--ctx", "--per-file", "--glob"], &["--files"])?;
    let pattern = parsed
        .positional
        .first()
        .ok_or("usage: explore PATTERN [PATH...] [--ctx N] [--per-file N] [--glob G] [--files]")?;
    let paths: Vec<String> = if parsed.positional.len() > 1 {
        parsed.positional[1..].to_vec()
    } else {
        vec![".".to_string()]
    };
    let ctx = parsed.number("--ctx", 3)?;
    let per_file = parsed.number("--per-file", 3)?;
    let counts = search(pattern, &paths, parsed.value("--glob"));

    if counts.is_empty() {
        return Err("no hits".into());
    }

    let total: u64 = counts.iter().map(|(_, count)| count).sum();
    let summary = counts
        .iter()
        .take(25)
        .map(|(name, count)| format!("{name} ({count})"))
        .collect::<Vec<_>>()
        .join(", ");
    let more = if counts.len() > 25 {
        format!(" +{} files", counts.len() - 25)
    } else {
        String::new()
    };
    println!("{total} hits in {} files: {summary}{more}", counts.len());

    if parsed.flag("--files") {
        return Ok(());
    }

    let mut used = summary.chars().count();

    for (index, (name, _)) in counts.iter().enumerate() {
        let chunk = format!("== {name}\n{}\n", block(name, pattern, ctx, per_file));

        if used + chunk.chars().count() > LIMIT {
            println!(
                "[{} more files not shown (8 KiB): narrow PATTERN, PATH or --glob]",
                counts.len() - index
            );
            return Ok(());
        }

        print!("{chunk}");
        used += chunk.chars().count();
    }

    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    finish(explore(args))
}
