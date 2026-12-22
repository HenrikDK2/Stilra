//! Fail when a source string literal ends in an ellipsis outside the reviewed allowlist.
//!
//! Clickable labels (menu items, rows, buttons) never end in "…" or "..." unless truncated
//! (docs/development/design.md). The ellipsis is for ongoing activity, placeholders, prompts and
//! truncation markers. Every such literal in packages/ and libs/ is listed once per file in
//! tools/scripts/checks/baselines/ellipsis-allowlist as `path|kind|text`, so a new one needs review. Entries that
//! no longer match must leave the list. Kinds: activity, placeholder, prompt, truncation, syntax
//! (usage and diagnostic text that is not interface copy).

use super::report::{finding, locate};
use crate::common::rustlex::{Kind, lex};
use crate::common::{Result, finish, process, repo};
use std::collections::BTreeSet;
use std::process::ExitCode;

const ALLOWLIST: &str = "tools/scripts/checks/baselines/ellipsis-allowlist";
const DESIGN: &str = "docs/development/design.md";
const KINDS: [&str; 5] = ["activity", "placeholder", "prompt", "truncation", "syntax"];

/// Contents of each string literal in a Rust source, in order; comments are skipped.
fn literals(source: &str) -> Vec<String> {
    lex(source)
        .into_iter()
        .filter(|token| token.kind == Kind::Str)
        .map(|token| contents(&token.value))
        .collect()
}

/// A literal's text without prefix, quotes or line continuations, newlines written as `\n`.
fn contents(token: &str) -> String {
    let body = token.trim_start_matches(['b', 'c']);
    let (raw, body) = match body.strip_prefix('r') {
        Some(rest) => (true, rest),
        None => (false, body),
    };
    let hashes = body.len() - body.trim_start_matches('#').len();
    let inner = &body[hashes + 1..body.len() - hashes - 1];
    let mut text = String::new();
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        if raw || c != '\\' {
            text.push(c);
        } else if chars.peek() == Some(&'\n') {
            while chars.next_if(|c| c.is_whitespace()).is_some() {}
        } else {
            text.push(c);
            text.extend(chars.next());
        }
    }
    text.replace('\n', "\\n")
}

fn ends_in_ellipsis(text: &str) -> bool {
    text.ends_with('…') || text.ends_with("...") || text.ends_with("\\u{2026}")
}

/// `path|kind|text` keys for the ellipsis-ending literals of one file.
fn found_in(path: &str, source: &str) -> BTreeSet<(String, String)> {
    literals(source)
        .into_iter()
        .filter(|text| ends_in_ellipsis(text))
        .map(|text| (path.to_string(), text))
        .collect()
}

type Entry = (String, String, String);

fn parse(list: &str) -> std::result::Result<Vec<Entry>, String> {
    let mut entries = Vec::new();
    for line in list.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(3, '|');
        match (parts.next(), parts.next(), parts.next()) {
            (Some(path), Some(kind), Some(text)) if KINDS.contains(&kind) => {
                entries.push((path.to_string(), kind.to_string(), text.to_string()));
            }
            _ => {
                return Err(format!(
                    "{ALLOWLIST}: bad entry `{line}`; use path|kind|text with kind in {KINDS:?}"
                ));
            }
        }
    }
    Ok(entries)
}

/// Test sources: files under `tests`, `benches`, `examples` or `*_tests` directories, and
/// `test.rs`, `tests.rs`, `*_test.rs` and `*_tests.rs` files.
pub(super) fn is_test(path: &str) -> bool {
    let mut parts: Vec<&str> = path.split('/').collect();
    let stem = parts.pop().and_then(|name| name.strip_suffix(".rs"));
    let test_name = |name: &str| name.ends_with("_tests") || name.ends_with("_test");
    parts
        .iter()
        .any(|dir| ["tests", "benches", "examples"].contains(dir) || dir.ends_with("_tests"))
        || stem.is_some_and(|stem| matches!(stem, "test" | "tests") || test_name(stem))
}

/// Compare the literals found with the reviewed list; returns one message per mismatch.
fn issues(found: &BTreeSet<(String, String)>, listed: &[Entry]) -> Vec<String> {
    let known: BTreeSet<(String, String)> = listed
        .iter()
        .map(|(path, _, text)| (path.clone(), text.clone()))
        .collect();
    let mut issues: Vec<String> = found
        .difference(&known)
        .map(|(path, text)| {
            finding(
                &locate(path, text),
                "ellipsis-label",
                &format!("\"{text}\" ends in an ellipsis, which clickable labels must not"),
                &format!("shorten the label, or list non-clickable text in {ALLOWLIST}"),
                DESIGN,
            )
        })
        .collect();
    issues.extend(known.difference(found).map(|(path, text)| {
        finding(
            &locate(path, text),
            "ellipsis-stale",
            &format!("\"{text}\" no longer ends in an ellipsis"),
            &format!("remove it from {ALLOWLIST}"),
            DESIGN,
        )
    }));
    issues
}

fn sources() -> Result<Vec<String>> {
    let args = [
        "ls-files",
        "--cached",
        "--others",
        "--exclude-standard",
        "--",
        "packages/**/*.rs",
        "libs/**/*.rs",
    ];
    let output = process::capture("git", &args)?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|path| !is_test(path))
        .map(String::from)
        .collect())
}

pub fn check() -> Result<()> {
    let root = repo::root();
    let mut found = BTreeSet::new();
    for path in sources()? {
        if let Ok(source) = std::fs::read_to_string(root.join(&path)) {
            found.extend(found_in(&path, &source));
        }
    }
    let text = std::fs::read_to_string(root.join(ALLOWLIST))
        .map_err(|error| format!("{ALLOWLIST}: {error}"))?;
    let problems = issues(&found, &parse(&text)?);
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

    fn found(source: &str) -> Vec<(String, String)> {
        found_in("a.rs", source).into_iter().collect()
    }

    #[test]
    fn finds_only_literals_that_end_in_an_ellipsis() {
        let source = r#"
            let a = PopupItem::new("Share on network…");
            let b = format!("{phase}…");
            let c = "Loading... please wait";
            let d = Button::new(area, "Stop sharing");
            let e = "usage ...";
            // "Commented…"
        "#;
        let texts: Vec<_> = found(source).into_iter().map(|(_, text)| text).collect();
        assert_eq!(texts, ["Share on network…", "usage ...", "{phase}…"]);
    }

    #[test]
    fn handles_escapes_and_several_literals_per_line() {
        assert_eq!(literals(r#"f("a\"b", "c…")"#), [r#"a\"b"#, "c…"]);
        assert!(literals("\"unterminated…").is_empty());
        assert_eq!(literals("x = '\"'; y = \"z\""), ["z"]);
    }

    #[test]
    fn parses_kinds_and_rejects_unknown_ones() {
        let list = "# note\n\na.rs|activity|Connecting…\nb.rs|syntax|x | y ...\n";
        let entries = parse(list).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].2, "x | y ...");
        assert!(parse("a.rs|clickable|Open…").is_err());
        assert!(parse("a.rs|activity").is_err());
    }

    #[test]
    fn reports_new_and_stale_literals() {
        let listed = parse("a.rs|activity|Old…\na.rs|prompt|Press keys…").unwrap();
        let seen = found_in("a.rs", "x(\"Press keys…\"); y(\"Open…\");");
        let problems = issues(&seen, &listed);
        assert_eq!(problems.len(), 2);
        assert!(problems[0].contains("Open…") && problems[0].contains("must not"));
        assert!(problems[1].contains("Old…") && problems[1].contains("remove"));
        assert!(issues(&found_in("a.rs", "x(\"Press keys…\");"), &listed[1..]).is_empty());
    }

    #[test]
    fn skips_test_sources() {
        for path in [
            "a/tests/b.rs",
            "a/src/tests.rs",
            "a/src/x_tests.rs",
            "a/examples/b.rs",
        ] {
            assert!(is_test(path), "{path}");
        }
        assert!(!is_test("a/src/menu.rs"));
    }

    #[test]
    fn finds_literals_that_span_lines() {
        let source = "Button::new(\n    \"Connect to a\n    server…\",\n);\nlet b = \"Open \\\n    later…\";";
        let texts: Vec<_> = found(source).into_iter().map(|(_, text)| text).collect();
        assert_eq!(texts, ["Connect to a\\n    server…", "Open later…"]);
    }

    #[test]
    fn finds_raw_strings_holding_quotes_and_skips_comments() {
        let source = "let a = r#\"Open \"x\" with…\"#;\nlet b = br\"Save…\"; // \"Note…\"\n/* \"Block…\" */ let c = '\"';";
        let texts: Vec<_> = found(source).into_iter().map(|(_, text)| text).collect();
        assert_eq!(texts, ["Open \"x\" with…", "Save…"]);
        assert_eq!(found("x(\"Open\\u{2026}\");")[0].1, "Open\\u{2026}");
    }

    #[test]
    fn scans_files_that_only_mention_test() {
        for path in [
            "a/src/latest.rs",
            "a/src/contest/b.rs",
            "a/src/testing.rs",
            "a/src/test_switch.rs",
        ] {
            assert!(!is_test(path), "{path}");
        }
        for path in [
            "a/src/hdr_tests/b.rs",
            "a/src/profile_test.rs",
            "a/benches/b.rs",
        ] {
            assert!(is_test(path), "{path}");
        }
    }
}
