//! Check ordinary Markdown heading fragments; source-code line anchors are out of scope.

use super::docs::{normalized, relative_targets, without_fences};
use crate::common::repo;
use std::collections::{BTreeMap, BTreeSet};

fn slug(text: &str) -> String {
    text.trim()
        .chars()
        .flat_map(char::to_lowercase)
        .filter_map(|ch| match ch {
            ' ' | '\t' => Some('-'),
            '-' | '_' => Some(ch),
            ch if ch.is_alphanumeric() => Some(ch),
            _ => None,
        })
        .collect()
}

fn heading(line: &str) -> Option<&str> {
    let line = line.trim_start();
    let marks = line.chars().take_while(|ch| *ch == '#').count();

    if (1..=6).contains(&marks) && line[marks..].starts_with(' ') {
        Some(line[marks..].trim().trim_end_matches('#').trim_end())
    } else {
        None
    }
}

fn anchors(markdown: &str) -> BTreeSet<String> {
    let prose = without_fences(markdown);
    let mut result = BTreeSet::new();
    let mut counts = BTreeMap::<String, usize>::new();
    let mut previous = "";

    for line in prose.lines() {
        let trimmed = line.trim();
        let setext = !previous.trim().is_empty()
            && !trimmed.is_empty()
            && (trimmed.chars().all(|ch| ch == '=')
                || trimmed.chars().all(|ch| ch == '-'));

        if let Some(title) = heading(line).or_else(|| setext.then_some(previous)) {
            let base = slug(title);
            let count = counts.entry(base.clone()).or_default();
            let mut candidate = base.clone();

            while result.contains(&candidate) {
                *count += 1;
                candidate = format!("{base}-{count}");
            }

            result.insert(candidate);
        }

        previous = line;
    }

    result
}

fn ordinary_fragment(fragment: &str) -> bool {
    !fragment.is_empty()
        && fragment
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
}

fn missing(markdown: &str, fragment: &str) -> bool {
    !anchors(markdown).contains(fragment)
        && !markdown.contains(&format!("id=\"{fragment}\""))
        && !markdown.contains(&format!("name=\"{fragment}\""))
}

pub fn problems(markdown_files: &[&String]) -> Vec<String> {
    let mut result = Vec::new();

    for source in markdown_files {
        let Ok(body) = std::fs::read_to_string(repo::root().join(source)) else {
            continue;
        };

        for target in relative_targets(&body) {
            let Some((path, fragment)) = target.split_once('#') else {
                continue;
            };

            if !ordinary_fragment(fragment) {
                continue;
            }

            let path = path.split('?').next().unwrap_or("");
            let destination = if path.is_empty() {
                source.to_string()
            } else if path.ends_with(".md") && !path.starts_with('/') {
                normalized(source, path)
            } else {
                continue;
            };

            if let Ok(doc) = std::fs::read_to_string(repo::root().join(destination))
                && missing(&doc, fragment)
            {
                result.push(format!("{source}: {target}"));
            }
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::missing;

    #[test]
    fn headings_support_duplicates_setext_and_inline_code() {
        let doc = "# App API\n## `wm --help`\n## App API\n\nSettings\n--------\n";

        for fragment in ["app-api", "app-api-1", "wm---help", "settings"] {
            assert!(!missing(doc, fragment), "{fragment}");
        }

        assert!(missing(doc, "removed-section"));
    }

    #[test]
    fn fenced_headings_are_not_anchors() {
        assert!(missing("```md\n# Hidden\n```\n", "hidden"));
    }
}
