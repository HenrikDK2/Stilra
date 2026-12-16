//! Markdown that runs `just <recipe>` must name a recipe that the root .justfile defines.

use crate::common::repo;
use crate::common::rx::re;
use std::collections::BTreeSet;

/// Recipe names: column-0 `name [parameters]: [dependencies]` lines. Settings, assignments
/// (`:=`), attributes, comments and recipe bodies do not match.
fn defined_recipes(justfile: &str) -> BTreeSet<String> {
    let definition = re(r"(?m)^([A-Za-z_][\w-]*)[^:\n]*:(?:[^=\n]|$)");

    definition
        .captures_iter(justfile)
        .filter_map(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .collect()
}

/// The lines of Markdown code: fenced block lines and inline code spans (prose excluded).
fn code_lines(markdown: &str) -> Vec<String> {
    let spans = re(r"`([^`\n]+)`");
    let mut code = Vec::new();
    let mut fence: Option<&str> = None;

    for line in markdown.lines() {
        match fence {
            Some(token) if line.starts_with(token) => fence = None,
            Some(_) => code.push(line.to_string()),
            None => match ["```", "~~~"].into_iter().find(|t| line.starts_with(t)) {
                Some(token) => fence = Some(token),
                None => code.extend(
                    spans
                        .captures_iter(line)
                        .filter_map(|c| c.get(1))
                        .map(|m| m.as_str().to_string()),
                ),
            },
        }
    }

    code
}

/// The recipe names that `just` commands in code name but the justfile does not define.
fn dangling_in(justfile: &str, markdown: &str) -> Vec<String> {
    let defined = defined_recipes(justfile);
    let mention = re(r"\bjust\s+([a-z][\w-]*)");
    let mut dangling = Vec::new();

    for line in code_lines(markdown) {
        for hit in mention.captures_iter(&line).filter_map(|c| c.get(1)) {
            if !defined.contains(hit.as_str()) {
                dangling.push(hit.as_str().to_string());
            }
        }
    }

    dangling
}

/// `file: just NAME` for every Markdown file that runs a recipe `.justfile` does not define.
pub(super) fn dangling_recipes(markdown_files: &[&String]) -> Vec<String> {
    let justfile = std::fs::read_to_string(repo::root().join(".justfile")).unwrap_or_default();
    let mut dangling = BTreeSet::new();

    for path in markdown_files {
        let text = std::fs::read_to_string(repo::root().join(path.as_str())).unwrap_or_default();

        for recipe in dangling_in(&justfile, &text) {
            dangling.insert(format!("{path}: just {recipe}"));
        }
    }

    dangling.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::{dangling_in, defined_recipes};

    #[test]
    fn recipes_are_definitions_not_settings_or_assignments() {
        let justfile = concat!(
            "set quiet := true\n",
            "export MODE := env(\"MODE\", \"fast\")\n",
            "# note: not a recipe\n",
            "[parallel]\n",
            "check-preflight: lint-preflight lint-format\n",
            "    echo body: not a recipe\n",
            "robustness target=\"\" iterations=\"20000\":\n",
            "    cargo test\n",
        );
        let names: Vec<String> = defined_recipes(justfile).into_iter().collect();

        assert_eq!(names, ["check-preflight", "robustness"]);
    }

    #[test]
    fn only_code_mentions_of_missing_recipes_are_reported() {
        let justfile = "check-docs:\n    true\n";
        let markdown = concat!(
            "Run `just check-docs` or just gate in prose.\n",
            "`just gone` and `just --summary` are checked.\n",
            "```sh\njust check-docs\njust vanished --flag\n```\n",
        );

        assert_eq!(dangling_in(justfile, markdown), ["gone", "vanished"]);
    }
}
