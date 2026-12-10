//! Pointer-only search over contracts, the architecture layout files and journey notes.

use super::context::Index;
use super::context_show::location;
use crate::common::Result;
use std::path::Path;

/// (location, line, ancestor context)
type Row = (String, String, String);

fn terms(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.' || c == '-'))
        .filter(|word| !word.is_empty())
        .map(String::from)
        .collect()
}

fn matches(words: &[String], text: &str) -> bool {
    let folded = text.to_lowercase();

    words.iter().all(|word| folded.contains(word.as_str()))
}

fn score(words: &[String], text: &str) -> usize {
    let folded = text.to_lowercase();

    words
        .iter()
        .filter(|word| folded.contains(word.as_str()))
        .count()
}

fn files(root: &Path, directory: &str, prefix: &str) -> Vec<std::path::PathBuf> {
    let mut found: Vec<_> = std::fs::read_dir(root.join(directory))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix) && n.ends_with(".md"))
        })
        .collect();

    found.sort();

    found
}

/// The numbered layout files are consecutive fragments of one tree. Rows keep their original
/// lines with ancestor context; valid source paths are not inferred.
fn layout_rows(root: &Path) -> Vec<Row> {
    let mut numbered: Vec<(u64, std::path::PathBuf)> =
        files(root, "docs/architecture", "architecture-layout-")
            .into_iter()
            .filter_map(|path| {
                let number = path
                    .file_stem()?
                    .to_str()?
                    .rsplit('-')
                    .next()?
                    .parse()
                    .ok()?;

                Some((number, path))
            })
            .collect();
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut rows = Vec::new();

    numbered.sort();

    for (_, path) in numbered {
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .into_owned();
        let text = std::fs::read_to_string(&path).unwrap_or_default();

        for (number, line) in text.lines().enumerate() {
            if line.trim().is_empty() || line.starts_with('#') || line.starts_with("```") {
                continue;
            }

            let indent = line.len() - line.trim_start().len();

            while stack.last().is_some_and(|(top, _)| *top >= indent) {
                stack.pop();
            }

            let context = stack
                .iter()
                .map(|(_, name)| name.as_str())
                .collect::<Vec<_>>()
                .join(" > ");
            let trimmed = line.trim();

            rows.push((
                format!("{relative}:{}", number + 1),
                trimmed.to_string(),
                context,
            ));
            stack.push((
                indent,
                trimmed.split("  ").next().unwrap_or("").trim().to_string(),
            ));
        }
    }

    rows
}

fn journey_rows(root: &Path) -> Vec<Row> {
    let separator = |line: &str| {
        line.starts_with('|')
            && line.ends_with('|')
            && line.len() > 2
            && line[1..line.len() - 1].chars().all(|c| " |:-".contains(c))
    };

    let mut rows = Vec::new();

    for path in files(root, "docs/testing", "journey-") {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

        if !(name.starts_with("journey-case-notes-") || name.starts_with("journey-nixos-vm")) {
            continue;
        }

        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .into_owned();
        let text = std::fs::read_to_string(&path).unwrap_or_default();

        for (number, line) in text.lines().enumerate() {
            let table_header =
                line.starts_with("| Surface |") || line.starts_with("| Guest coverage |");

            if (line.starts_with('|') || line.starts_with("- "))
                && !separator(line)
                && !table_header
            {
                rows.push((
                    format!("{relative}:{}", number + 1),
                    line.to_string(),
                    String::new(),
                ));
            }
        }
    }

    rows
}

pub fn search(root: &Path, index: &Index, query: &str, kind: Option<&str>) -> Result<Vec<String>> {
    let words = terms(query);

    if words.is_empty() {
        return Err("search requires a nonempty query".to_string());
    }

    let mut results: Vec<(usize, String)> = Vec::new();

    for (id, entry) in index.iter() {
        if kind.is_some_and(|wanted| wanted != entry.kind) {
            continue;
        }

        let heading = entry.heading.as_deref().unwrap_or("");
        let label = format!("{id} {} {heading} {}", entry.file, entry.aliases.join(" "));

        if matches(&words, &format!("{label}\n{}", entry.body)) {
            results.push((
                score(&words, &label),
                format!(
                    "{id} | {} | {}",
                    location(entry),
                    entry.heading.as_deref().unwrap_or(&entry.file)
                ),
            ));
        }
    }

    for (category, rows) in [
        ("layout", layout_rows as fn(&Path) -> Vec<Row>),
        ("journey", journey_rows),
    ] {
        if kind.is_some_and(|wanted| wanted != category) {
            continue;
        }

        for (place, line, context) in rows(root) {
            if matches(&words, &format!("{line} {context}")) {
                let prefix = if context.is_empty() {
                    String::new()
                } else {
                    format!("{context} > ")
                };

                results.push((score(&words, &line), format!("{place} | {prefix}{line}")));
            }
        }
    }

    results.sort_by_key(|(points, _)| std::cmp::Reverse(*points));

    Ok(results.into_iter().map(|(_, text)| text).collect())
}
