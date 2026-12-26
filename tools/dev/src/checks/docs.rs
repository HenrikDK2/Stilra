//! Keep docs concise, linked and links unbroken.
//!
//! 1. Every tracked file under docs/ must be reachable by markdown links from README.md or
//!    docs/README.md, followed transitively. A non-markdown file also counts
//!    when tools/scripts/, the justfile, packages/, libs/ or a reachable doc names its path (relative
//!    to that doc). Delete docs that nothing links to (git keeps history).
//! 2. No tracked markdown file may contain a broken relative link.
//! 3. The Nix guide's unfree allow-list matches flake.nix.
//! 4. Docs paths under docs/ or tools/scripts/ must exist, and `just <recipe>` in Markdown code must
//!    name a recipe that .justfile defines (see `docs_recipes`).
//! 5. Every technique in tools/perf/techniques.toml has its required fields (see `techniques`).

use crate::common::rx::{find_unless_preceded, re};
use crate::common::{Result, finish, git, repo};
use std::collections::BTreeSet;
use std::path::Path;
use std::process::ExitCode;

const ROOT_DOCS: &[&str] = &["README.md", "docs/README.md"];
/// Directories whose files may name docs by path without linking them.
/// Copied from the harness file by file, so the paths it names are the harness's own.
const HARNESS_COPY: &str = ".opencode/compact/";
const CODE_REFERENCE_ROOTS: &[&str] = &["tools/scripts", "packages", "libs", ".justfile"];
fn read(path: &str) -> Option<String> {
    std::fs::read_to_string(repo::root().join(path)).ok()
}

fn read_lossy(path: &str) -> String {
    std::fs::read(repo::root().join(path))
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default()
}

fn exists(path: &str) -> bool {
    repo::root().join(path).exists()
}

/// Remove fenced blocks: a line starting with three backticks or tildes up to the next line
/// starting with the same three characters (that line's remainder stays), like
/// `^(```|~~~).*?^\1` in multiline mode.
pub(super) fn without_fences(markdown: &str) -> String {
    let lines: Vec<&str> = markdown.split_inclusive('\n').collect();
    let mut out = String::new();
    let mut index = 0;

    while index < lines.len() {
        let line = lines[index];
        let token = ["```", "~~~"].into_iter().find(|t| line.starts_with(t));
        let close = token.and_then(|t| {
            (index + 1..lines.len())
                .find(|&j| lines[j].starts_with(t))
                .map(|j| (t, j))
        });

        match close {
            Some((token, end)) => {
                out.push_str(&lines[end][token.len()..]);
                index = end + 1;
            }
            None => {
                out.push_str(line);
                index += 1;
            }
        }
    }

    out
}

/// The relative link targets of a markdown text, code excluded.
pub(super) fn relative_targets(markdown: &str) -> Vec<String> {
    let prose = without_fences(markdown);
    let prose = re(r"`[^`\n]*`").replace_all(&prose, "");
    let inline = re(r#"\]\(\s*<?([^)\s>]+)>?(?:\s+"[^"]*")?\s*\)"#);
    let reference = re(r"(?m)^\s{0,3}\[[^\]]+\]:\s*<?(\S+?)>?(?:\s+.*)?$");
    let external = re(r"^([a-zA-Z][a-zA-Z0-9+.-]*:|//)");

    inline
        .captures_iter(&prose)
        .chain(reference.captures_iter(&prose))
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_string()))
        .filter(|target| !external.is_match(target))
        .collect()
}

pub fn link_targets(markdown: &str) -> Vec<String> {
    relative_targets(markdown)
        .into_iter()
        .filter(|target| !target.starts_with('#'))
        .map(|target| {
            target
                .split('#')
                .next()
                .unwrap_or("")
                .split('?')
                .next()
                .unwrap_or("")
                .to_string()
        })
        .collect()
}

/// `target` joined to the directory of `source`, with `.` and `..` resolved lexically.
pub(super) fn normalized(source: &str, target: &str) -> String {
    let joined = Path::new(source)
        .parent()
        .unwrap_or(Path::new(""))
        .join(target);
    let mut parts: Vec<String> = Vec::new();

    for part in joined.iter().map(|p| p.to_string_lossy().into_owned()) {
        match part.as_str() {
            ".." => {
                parts.pop();
            }
            "." => {}
            _ => parts.push(part),
        }
    }

    parts.join("/")
}

fn broken_links(markdown_files: &[&String]) -> Vec<String> {
    let mut broken = Vec::new();

    for source in markdown_files {
        for target in link_targets(&read_lossy(source)) {
            if !target.is_empty()
                && !target.starts_with('/')
                && !exists(&normalized(source, &target))
            {
                broken.push(format!("{source}: {target}"));
            }
        }
    }

    broken
}

fn reachable_docs(files: &[String]) -> BTreeSet<String> {
    let mut reached = BTreeSet::new();
    let mut queue: Vec<String> = ROOT_DOCS
        .iter()
        .filter(|r| repo::root().join(r).is_file())
        .map(|r| r.to_string())
        .collect();

    while let Some(source) = queue.pop() {
        if !reached.insert(source.clone()) || !source.ends_with(".md") {
            continue;
        }

        for target in link_targets(&read_lossy(&source)) {
            if target.is_empty() || target.starts_with('/') {
                continue;
            }

            let destination = normalized(&source, &target);
            let full = repo::root().join(&destination);

            if full.is_file() {
                queue.push(destination);
            } else if full.is_dir() {
                // perf-ok: per-item string, count bounded by the input list
                let prefix = format!("{}/", destination.trim_end_matches('/'));
                queue.extend(files.iter().filter(|p| p.starts_with(&prefix)).cloned());
            }
        }
    }

    reached
}

/// Candidates named by code, or by a reachable doc relative to its own directory.
fn named(files: &[String], candidates: &[&String], reached: &BTreeSet<String>) -> BTreeSet<String> {
    let mut names = BTreeSet::new();

    for path in files {
        let is_code = CODE_REFERENCE_ROOTS
            .iter()
            .any(|root| path == root || path.starts_with(&format!("{root}/")));

        if let Some(text) = is_code.then(|| read(path)).flatten()
            && text.contains("docs/")
        {
            names.extend(
                candidates
                    .iter()
                    .filter(|doc| text.contains(doc.as_str()))
                    .map(|d| d.to_string()),
            );
        }
    }

    for source in reached.iter().filter(|s| s.ends_with(".md")) {
        let text = read_lossy(source);
        let directory = Path::new(source).parent().unwrap_or(Path::new(""));

        for path in candidates {
            if let Ok(relative) = Path::new(path.as_str()).strip_prefix(directory)
                && text.contains(&relative.to_string_lossy().into_owned())
            {
                names.insert(path.to_string());
            }
        }
    }

    names
}

fn unreachable_docs(files: &[String]) -> Vec<String> {
    let reached = reachable_docs(files);
    let orphans: Vec<&String> = files
        .iter()
        .filter(|p| p.starts_with("docs/") && !reached.contains(*p))
        .collect();
    let candidates: Vec<&String> = orphans
        .iter()
        .copied()
        .filter(|p| !p.ends_with(".md"))
        .collect();

    if candidates.is_empty() {
        return orphans.into_iter().cloned().collect();
    }

    let named = named(files, &candidates, &reached);

    orphans
        .into_iter()
        .filter(|p| !named.contains(*p))
        .cloned()
        .collect()
}

/// Where `named` has to exist when `file` names it.
fn target(file: &str, named: &str) -> String {
    let home = if file.starts_with(HARNESS_COPY) {
        ".agent-harness/"
    } else {
        ""
    };
    format!("{home}{named}")
}

/// `file: path` for every named docs/ path that does not exist, and every named tools/scripts/ path
/// in Markdown. Catches scripts, recipes, comments and docs that still name a doc after a move
/// or deletion. Wildcards and `<placeholder>` paths are skipped.
fn dangling_doc_paths(root: &Path, files: &[String]) -> Vec<String> {
    let pattern = re(r"(?:docs|tools/scripts)/(?:[\w.-]+/)*[\w-]+(?:\.[A-Za-z0-9]+)?");
    let mut dangling = BTreeSet::new();

    for path in files {
        // The verbatim upstream tests name synthetic documentation fixtures.
        if path.starts_with(HARNESS_COPY) && path.ends_with(".test.ts") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(root.join(path)) else {
            continue;
        };
        let markdown = path.ends_with(".md");

        if !text.contains("docs/") && !(markdown && text.contains("tools/scripts/")) {
            continue;
        }

        for hit in find_unless_preceded(pattern, &text, |c| {
            c.is_alphanumeric() || "_/.-".contains(c)
        }) {
            let following = text[hit.end()..].chars().next();

            if matches!(following, Some('*' | '<' | '{' | '$'))
                || (hit.as_str().starts_with("tools/scripts/") && !markdown)
            {
                continue;
            }

            if !root.join(target(path, hit.as_str())).exists() {
                dangling.insert(format!("{path}: {}", hit.as_str()));
            }
        }
    }

    dangling.into_iter().collect()
}

fn section(title: &str, items: &[String]) -> Option<String> {
    (!items.is_empty()).then(|| format!("{title}\n  {}", items.join("\n  ")))
}

fn problems_in(files: &[String]) -> Vec<String> {
    let markdown: Vec<&String> = files.iter().filter(|p| p.ends_with(".md")).collect();
    let sections = [
        section(
            "paths under docs/ or tools/scripts/ that do not exist (point at the new location):",
            &dangling_doc_paths(repo::root(), files),
        ),
        section(
            "just recipes not defined in .justfile (fix the name):",
            &super::docs_recipes::dangling_recipes(&markdown),
        ),
        section(
            "docs not linked from README.md or docs/README.md (link or delete):",
            &unreachable_docs(files),
        ),
        section("broken relative links:", &broken_links(&markdown)),
        section(
            "broken Markdown heading links:",
            &super::docs_anchors::problems(&markdown),
        ),
    ];

    sections.into_iter().flatten().collect()
}

pub fn check() -> Result<()> {
    if [".agent-harness", ".claude", ".opencode", "docs/agents"]
        .iter()
        .any(|path| repo::root().join(path).exists())
    {
        super::harness::check()?;
    }

    let files = git::working_files(&[])?;
    let mut problems = super::docs_style::problems(&files);
    let files: Vec<String> = files
        .into_iter()
        .filter(|p| repo::root().join(p).is_file())
        .collect();
    problems.extend(problems_in(&files));
    problems.extend(super::docs_unfree::problems());
    problems.extend(super::techniques::problems());

    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

pub fn run(_args: &[String]) -> ExitCode {
    finish(check())
}

#[cfg(test)]
mod path_tests;

#[cfg(test)]
mod tests {
    use super::{link_targets, normalized, target, without_fences};

    #[test]
    fn the_copied_plugin_names_paths_of_the_harness() {
        let named = "docs/agents/roles";
        let copy = target(".opencode/compact/x.ts", named);
        assert_eq!(copy, format!(".agent-harness/{named}"));
        for ours in [".opencode/opencode.jsonc", "bin/agent", "docs/README.md"] {
            assert_eq!(target(ours, named), named);
        }
    }

    #[test]
    fn links_in_code_are_ignored_and_external_targets_skipped() {
        let text = concat!(
            "[a](x/y.md#h) `[b](no.md)` [c](https://e.org) [d](#top)\n",
            "```\n[e](fenced.md)\n```\n[f]: ../z.md\n"
        );

        assert_eq!(link_targets(text), ["x/y.md", "../z.md"]);
        assert_eq!(without_fences("a\n```\nb\n```\nc\n"), "a\n\nc\n");
    }

    #[test]
    fn normalizes_parent_segments() {
        assert_eq!(normalized("x/a/b.md", "../c/./d.md"), "x/c/d.md");
    }
}
