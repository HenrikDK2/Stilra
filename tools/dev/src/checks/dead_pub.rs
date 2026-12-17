//! Fail when a plain `pub` fn, struct, enum, trait or type alias is named nowhere else in
//! the workspace. rustc cannot see this across crates: `pub` marks an item reachable, so an item
//! nothing calls stays silent. One lexed pass counts identifier tokens (comments and strings
//! excluded) over every tracked source; a definition whose name occurs exactly once is dead.
//! Names shared with another item or a method elsewhere count as used, which keeps the check
//! cheap and free of false positives. Constants are exempt: protocol and ABI tables list every
//! value of the wire format, used or not. Delete the item, or use it from its test.

use super::report::finding;
use crate::common::rustlex::{Kind, lex_each};
use crate::common::{Result, finish, git, repo};
use std::collections::HashMap;
use std::process::ExitCode;

const ITEMS: [&str; 5] = ["fn", "struct", "enum", "trait", "type"];
/// Attributes that make an item reachable from outside Rust source.
const EXPORTED: [&str; 7] = [
    "no_mangle",
    "export_name",
    "proc_macro",
    "proc_macro_derive",
    "proc_macro_attribute",
    "test",
    "bench",
];

struct Definition {
    name: String,
    file: usize,
    offset: usize,
}

/// Identifier counts over all sources, and the plain-`pub` definitions found.
fn scan(sources: &[String]) -> (HashMap<&str, usize>, Vec<Definition>) {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    let mut definitions = Vec::new();
    for (file, text) in sources.iter().enumerate() {
        let mut recent: Vec<(Kind, &str, usize)> = Vec::new();
        lex_each(text, |kind, start, end| {
            if matches!(kind, Kind::Cmt | Kind::Doc) {
                return;
            }
            let token = &text[start..end];
            if kind == Kind::Id {
                *counts.entry(token).or_insert(0) += 1;
            } else if kind == Kind::Num {
                // The lexer reads the tuple access in `self.0.name` as one number token.
                for part in token.split('.').skip(1) {
                    let name = part
                        .split(|c: char| !c.is_alphanumeric() && c != '_')
                        .next();
                    if let Some(name) = name
                        .filter(|name| name.starts_with(|c: char| c.is_alphabetic() || c == '_'))
                    {
                        *counts.entry(name).or_insert(0) += 1;
                    }
                }
            }
            recent.push((kind, token, start));
        });
        for (index, &(kind, token, _)) in recent.iter().enumerate() {
            if kind != Kind::Id || !ITEMS.contains(&token) || index == 0 {
                continue;
            }
            let Some(&(_, name, offset)) = recent.get(index + 1) else {
                continue;
            };
            // `pub [const|async|unsafe]* fn name`; `pub(crate)` has a `(` before the keyword.
            let mut before = index;
            while before > 0 && matches!(recent[before - 1].1, "const" | "async" | "unsafe") {
                before -= 1;
            }
            let public = before > 0 && recent[before - 1].1 == "pub";
            let window = &recent[index.saturating_sub(24)..index];
            let exported = window.iter().any(|(_, text, _)| EXPORTED.contains(text));
            if public
                && !exported
                && recent[index + 1].0 == Kind::Id
                && name != "main"
                && name != "_"
            {
                definitions.push(Definition {
                    name: name.to_string(),
                    file,
                    offset,
                });
            }
        }
    }
    (counts, definitions)
}

pub fn check() -> Result<()> {
    let root = repo::root();
    let paths: Vec<String> = git::working_files(&["packages", "libs", "tools"])?
        .into_iter()
        .filter(|path| path.ends_with(".rs"))
        .collect();
    let mut kept = Vec::new();
    let mut sources = Vec::new();
    for path in paths {
        if let Ok(text) = std::fs::read_to_string(root.join(&path)) {
            kept.push(path);
            sources.push(text);
        }
    }
    let (counts, definitions) = scan(&sources);
    let problems: Vec<String> = definitions
        .iter()
        .filter(|definition| counts.get(definition.name.as_str()) == Some(&1))
        .map(|definition| {
            let text = &sources[definition.file];
            let line = text[..definition.offset].matches('\n').count() + 1;
            finding(
                &format!("{}:{line}", kept[definition.file]),
                "dead-pub",
                &format!(
                    "`pub` item `{}` is named nowhere else in the workspace",
                    definition.name
                ),
                "delete it, or call it from a test or caller",
                "docs/development/coding-style.md#code-and-ownership",
            )
        })
        .collect();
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
mod tests {
    use super::*;

    fn dead(files: &[&str]) -> Vec<String> {
        let sources: Vec<String> = files.iter().map(|text| (*text).to_string()).collect();
        let (counts, definitions) = scan(&sources);
        definitions
            .into_iter()
            .filter(|definition| counts[definition.name.as_str()] == 1)
            .map(|definition| definition.name)
            .collect()
    }

    #[test]
    fn flags_only_plain_pub_items_named_once() {
        let a = "pub fn used() {}\npub fn lonely() {}\npub(crate) fn scoped() {}\nfn private() {}\npub const fn konst() {}";
        let b = "fn x() { used(); } // lonely\nconst S: &str = \"konst\";";
        assert_eq!(dead(&[a, b]), ["lonely", "konst"]);
    }

    #[test]
    fn exported_and_test_items_are_not_flagged() {
        assert!(dead(&["#[unsafe(no_mangle)]\npub extern \"C\" fn hook() {}\n#[test]\npub fn t() {}\npub fn main() {}"]).is_empty());
    }
}
