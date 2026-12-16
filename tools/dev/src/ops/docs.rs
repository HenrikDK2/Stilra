//! `section` and `layout`: Markdown lookups (ports of section and layout.py).

use crate::common::{Result, finish, scan::files_with_extension};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const SOURCE_MAP: &str = "docs/reference/source-map.md";

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn layout_lines() -> Result<Vec<String>> {
    let text = std::fs::read_to_string(SOURCE_MAP)
        .map_err(|error| format!("Cannot read {SOURCE_MAP}: {error}"))?;
    let mut source = text.lines();
    source
        .find(|line| line.starts_with("```"))
        .ok_or_else(|| format!("No fenced layout block in {SOURCE_MAP}."))?;
    let mut lines = Vec::new();

    for line in source {
        if line.starts_with("```") {
            return Ok(lines);
        }

        lines.push(line.to_string());
    }

    Err(format!("Unclosed layout block in {SOURCE_MAP}."))
}

fn layout(words: &[String]) -> Result<()> {
    if words.first().is_some_and(|word| word == "--tests") {
        let [_, word] = words else {
            return Err("usage: layout --tests WORD".into());
        };
        return super::layout_tests::run(word);
    }

    if words.is_empty() {
        return Err("usage: layout <word>...".into());
    }

    let lines = layout_lines()?;
    let mut keep = std::collections::BTreeSet::new();

    for (index, line) in lines.iter().enumerate() {
        // perf-ok: per-item string, count bounded by the input list
        let lower = line.to_lowercase();

        if !words
            .iter()
            .any(|word| lower.contains(&word.to_lowercase()))
        {
            continue;
        }

        let mut level = indent(line);

        for earlier in (0..index).rev() {
            if indent(&lines[earlier]) < level {
                keep.insert(earlier);
                level = indent(&lines[earlier]);
            }
        }

        keep.insert(index);
        let mut end = index + 1;

        while end < lines.len() && indent(&lines[end]) > indent(line) {
            keep.insert(end);
            end += 1;
        }
    }

    if keep.is_empty() {
        return Err(format!(
            "No layout entry matches {}. Search {SOURCE_MAP}.",
            words.join(" ")
        ));
    }

    for index in keep {
        println!("{}", lines[index]);
    }

    Ok(())
}

fn markdown_files(dir: &Path) -> Vec<PathBuf> {
    files_with_extension(dir, "md")
}

fn candidates(name: &str) -> Result<Vec<PathBuf>> {
    let path = Path::new(name);

    let first: Vec<PathBuf> = if path.is_file() {
        vec![path.to_path_buf()]
    } else {
        let stem = path
            .file_name()
            .map(|n| n.to_string_lossy().trim_end_matches(".md").to_string())
            .unwrap_or_default();
        let found: Vec<PathBuf> = markdown_files(Path::new("docs"))
            .into_iter()
            .filter(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy() == format!("{stem}.md"))
            })
            .collect();

        if found.is_empty() {
            return Err(format!(
                "No doc {name}. Try `just layout WORD` or `rg --files docs | rg {stem}`."
            ));
        }

        found
    };
    let file_name = first[0].file_name().unwrap().to_string_lossy().to_string();
    let prefix = file_name
        .trim_end_matches(".md")
        .split('-')
        .next()
        .unwrap_or("")
        .to_string();
    let parent = first[0].parent().unwrap_or(Path::new("")).to_path_buf();
    let mut related: Vec<PathBuf> = std::fs::read_dir(if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        &parent
    })
    .map(|dir| {
        dir.flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name().is_some_and(|n| {
                    let n = n.to_string_lossy();
                    n.starts_with(&prefix) && n.ends_with(".md")
                })
            })
            .collect()
    })
    .unwrap_or_default();
    related.sort_unstable();
    let mut all = first;

    for path in related.into_iter().chain(markdown_files(Path::new("docs"))) {
        if !all.contains(&path) {
            all.push(path);
        }
    }

    Ok(all)
}

/// Lines of the section whose heading best matches `want`.
fn section_lines<'a>(lines: &[&'a str], want: &str) -> Option<Vec<&'a str>> {
    let want = want.to_lowercase();
    let headings: Vec<(usize, usize, String)> = lines
        .iter()
        .enumerate()
        .filter_map(|(number, line)| {
            let level = line.bytes().take_while(|b| *b == b'#').count();

            if level == 0 || !line[level..].starts_with(' ') {
                return None;
            }

            Some((number, level, line[level + 1..].to_string()))
        })
        .collect();
    let found = headings
        .iter()
        .find(|h| h.2.to_lowercase() == want)
        .or_else(|| headings.iter().find(|h| h.2.to_lowercase().contains(&want)))?;
    let end = headings
        .iter()
        .find(|h| h.0 > found.0 && h.1 <= found.1)
        .map_or(lines.len(), |h| h.0);

    Some(lines[found.0..end].to_vec())
}

fn section(args: &[String]) -> Result<()> {
    let [name, heading] = args else {
        return Err("usage: section <doc> <heading>".into());
    };

    for path in candidates(name)? {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();

        if let Some(found) = section_lines(&lines, heading) {
            if path.to_string_lossy() != name.as_str() {
                println!("<!-- {} -->", path.display());
            }

            println!("{}", found.join("\n"));

            return Ok(());
        }
    }

    Err(format!(
        "No heading matching '{heading}' in {name} or the other docs. Try `just ctx outline {name}`."
    ))
}

pub fn run_layout(args: &[String]) -> ExitCode {
    finish(layout(args))
}

pub fn run_section(args: &[String]) -> ExitCode {
    finish(section(args))
}
