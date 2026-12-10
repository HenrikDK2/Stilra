//! Markdown heading discovery and documentation budget audit.
//!
//!   docs-context find QUERY            headings and filenames matching QUERY, ranges only
//!   docs-context check [--strict-size] line count, section size and link findings

use crate::common::rx::re;
use crate::common::{Result, repo};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const SIZE_LIMIT: usize = 8192;
const LINE_LIMIT: usize = 150;

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();

        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|e| e == "md") {
            out.push(path);
        }
    }
}

fn documents() -> Vec<PathBuf> {
    let mut docs = Vec::new();

    collect(&repo::root().join("docs"), &mut docs);
    docs.sort();
    docs.insert(0, repo::root().join("AGENTS.md"));

    docs
}

/// (line index, title) of headings outside fences; a fence closes on a marker at least as long.
fn headings(lines: &[&str]) -> Vec<(usize, String)> {
    let fence = re(r"^\s{0,3}(`{3,}|~{3,})");
    let heading = re(r"^(#{1,6})\s+(.+?)\s*$");
    let mut open: Option<String> = None;
    let mut found = Vec::new();

    for (index, line) in lines.iter().enumerate() {
        if let Some(marker) = fence.captures(line) {
            let token = marker[1].to_string();

            match &open {
                None => open = Some(token),
                Some(current)
                    if token.as_bytes()[0] == current.as_bytes()[0]
                        && token.len() >= current.len() =>
                {
                    open = None
                }

                Some(_) => {}
            }

            continue;
        }

        if open.is_none()
            && let Some(title) = heading.captures(line)
        {
            found.push((index, title[2].to_string()));
        }
    }

    found
}

/// (first line 1-based, last line, title)
fn sections(lines: &[&str]) -> Vec<(usize, usize, String)> {
    let found = headings(lines);
    let mut out = Vec::new();

    match found.first() {
        None => out.push((1, lines.len(), "(document)".to_string())),
        Some((first, _)) if *first > 0 => out.push((1, *first, "(preamble)".to_string())),
        _ => {}
    }

    for (n, (start, title)) in found.iter().enumerate() {
        out.push((
            start + 1,
            found.get(n + 1).map_or(lines.len(), |next| next.0),
            title.clone(),
        ));
    }

    out
}

fn audit(path: &Path, query: Option<&[String]>, totals: &mut [usize; 3]) -> Result<()> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let relative = path
        .strip_prefix(repo::root())
        .unwrap_or(path)
        .display()
        .to_string();

    if query.is_none() && lines.len() > LINE_LIMIT {
        println!("LINES {relative}: {} > {LINE_LIMIT}", lines.len());
        totals[0] += 1;
    }

    for (start, end, title) in sections(&lines) {
        let size = lines[start - 1..end].concat().len();

        if let Some(words) = query {
            let haystack = format!("{relative} {title}").to_lowercase();

            if words.iter().all(|word| haystack.contains(word.as_str())) {
                println!("{relative}:{start}-{end} {title} ({size} B)");
            }
        } else if size > SIZE_LIMIT {
            println!("SIZE {relative}:{start}-{end} {title}: {size} B");
            totals[1] += 1;
        }
    }

    if query.is_none() {
        let target = re(r"\]\(([^\s)]+)\)");
        let mut targets: Vec<&str> = target
            .captures_iter(&text)
            .filter_map(|c| c.get(1))
            .map(|m| m.as_str())
            .collect();

        targets.sort_unstable();
        targets.dedup();

        for link in targets {
            let local =
                !(link.contains("://") || link.starts_with('#') || link.starts_with("mailto:"));
            let dest = link.split('#').next().unwrap_or("");

            if local
                && !dest.is_empty()
                && !path.parent().unwrap_or(Path::new("")).join(dest).exists()
            {
                println!("LINK {relative}: {link} (missing target)");
                totals[2] += 1;
            }
        }
    }

    Ok(())
}

fn execute(args: &[String]) -> Result<bool> {
    let (command, rest) = args
        .split_first()
        .ok_or("usage: docs-context find QUERY | check [--strict-size]")?;
    let query: Option<Vec<String>> = match command.as_str() {
        "find" => Some(
            rest.iter()
                .flat_map(|q| {
                    q.to_lowercase()
                        .split_whitespace()
                        .map(String::from)
                        .collect::<Vec<_>>()
                })
                .collect(),
        ),
        "check" => None,
        other => return Err(format!("unknown command {other}")),
    };

    let strict = rest.iter().any(|a| a == "--strict-size");
    let mut totals = [0usize; 3];

    for path in documents() {
        audit(&path, query.as_deref(), &mut totals)?;
    }

    if query.is_some() {
        return Ok(true);
    }

    println!(
        "Summary: {} line, {} size, {} missing-link findings",
        totals[0], totals[1], totals[2]
    );

    Ok(!(totals[0] > 0 || (strict && totals[1] > 0)))
}

pub fn run(args: &[String]) -> ExitCode {
    match execute(args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            eprintln!("docs-context: {message}");

            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{headings, sections};

    #[test]
    fn fenced_lines_are_not_headings() {
        let lines = ["# A", "```", "# example", "```", "## B"];

        assert_eq!(
            headings(&lines).iter().map(|(n, _)| *n).collect::<Vec<_>>(),
            [0, 4]
        );
    }

    #[test]
    fn preamble_and_whole_document_sections() {
        assert_eq!(
            sections(&["x", "# A"]),
            [(1, 1, "(preamble)".to_string()), (2, 2, "A".to_string())]
        );
        assert_eq!(sections(&["x", "y"]), [(1, 2, "(document)".to_string())]);
    }
}
