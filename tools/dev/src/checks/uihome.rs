//! Fail when UI component code appears outside its home, libs/toolkit/ui (widgets).
//!
//! One component library serves every surface (docs/development/design.md, Reuse).
//! Surfaces under packages/** and libs/facade/** compose `stilra_ui::widgets` and paint text
//! and separators through `Brush`; they do not build components of their own.
//!
//! A component, operationally, is code outside the ui crate that either
//!   primitive  calls a low-level shape primitive on a painter (`painter.` or `ui.` followed by
//!              fill|ring|line|glyph|file_symbol|file_icon|hover|focus_ring|focus_ring_gap();
//!   text       lays out glyphs by hand: `brush.text.label(` or `.ink_bounds(`;
//!   shadow     declares its own `struct Painter` or `struct Brush` beside the ui ones;
//!   component  declares a struct or enum next to a `fn paint*(&self, .. Brush|Painter ..)`
//!              and a hover/pressed/focused bool field (state a ui widget would own).
//!
//! tools/scripts/checks/baselines/ui-home-baseline lists what the consolidation left, one
//! `path|kind|count|reason` per line. It may only shrink: a new file or a larger count fails,
//! and an entry whose count dropped or vanished is stale. `--catalog` prints the widgets.

use crate::common::rx::re;
use crate::common::{Result, finish, git, repo};
use std::collections::BTreeMap;
use std::process::ExitCode;

const BASELINE: &str = "tools/scripts/checks/baselines/ui-home-baseline";
const HOME: &str = "libs/toolkit/ui/src/widgets";
const EXEMPT: &str = "packages/stilra-wm/main/";

type Found = BTreeMap<String, BTreeMap<&'static str, usize>>;

fn is_test(name: &str) -> bool {
    ["/test/", "/tests/", "/benches/", "/examples/"]
        .iter()
        .any(|dir| name.contains(dir))
        || re(r"test[a-z_]*\.rs$").is_match(name)
}

fn candidates() -> Result<Vec<String>> {
    let paths = ["packages/**/*.rs", "libs/facade/**/*.rs"];
    let files = git::files_matching(r"\b(Painter|Brush)\b", &paths)?;

    Ok(files
        .into_iter()
        .filter(|name| !name.starts_with(EXEMPT) && !is_test(name))
        .collect())
}

fn inspect(text: &str) -> BTreeMap<&'static str, usize> {
    let primitive = re(concat!(
        r"\b(?:painter|ui)\s*\.\s*",
        r"(?:fill|ring|line|glyph|file_symbol|file_icon|hover|focus_ring|focus_ring_gap)\("
    ));
    let label = re(r"\b(?:brush|painter)\s*\.\s*text\s*\.\s*label\(|\.ink_bounds\(");
    let shadow = re(r"(?m)^\s*(?:pub(?:\([a-z]+\))?\s+)?struct\s+(?:Painter|Brush)\b");
    let types = re(r"(?m)^\s*(?:pub(?:\([a-z]+\))?\s+)?(?:struct|enum)\s+\w+");
    let paint_fn =
        re(r"fn\s+paint\w*\s*(?:<[^>]*>)?\(\s*&(?:mut\s+)?self[^)]*\b(?:Brush|Painter)\b");
    let state = re(concat!(
        r"\b(?:struct\s+\w+(?:<[^>{]*>)?\s*\{|enum\s+\w+(?:<[^>{]*>)?\s*\{)[^}]*?",
        r"\b(?:hover(?:ed)?|pressed|focused|active)\s*:\s*bool"
    ));
    let mut found = BTreeMap::new();
    let type_count = types.find_iter(text).count();

    found.insert("primitive", primitive.find_iter(text).count());
    found.insert("text", label.find_iter(text).count());
    found.insert("shadow", shadow.find_iter(text).count());

    if type_count > 0 && paint_fn.is_match(text) && state.is_match(text) {
        found.insert("component", type_count);
    }

    found.retain(|_, count| *count > 0);

    found
}

fn scan() -> Result<Found> {
    let mut found = Found::new();

    for name in candidates()? {
        let bytes = std::fs::read(repo::root().join(&name)).map_err(|e| format!("{name}: {e}"))?;

        found.insert(name, inspect(&String::from_utf8_lossy(&bytes)));
    }

    Ok(found)
}

fn baseline() -> Result<BTreeMap<(String, String), usize>> {
    let text = std::fs::read_to_string(repo::root().join(BASELINE))
        .map_err(|e| format!("{BASELINE}: {e}"))?;
    let mut entries = BTreeMap::new();

    for line in text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
    {
        let mut parts = line.splitn(4, '|').map(str::trim);
        let (Some(path), Some(kind), Some(count)) = (parts.next(), parts.next(), parts.next())
        else {
            return Err(format!("{BASELINE}: malformed line: {line}"));
        };
        let count = count
            .parse()
            .map_err(|_| format!("{BASELINE}: bad count in: {line}"))?;

        entries.insert((path.to_string(), kind.to_string()), count);
    }

    Ok(entries)
}

fn message(kind: &str, n: usize) -> String {
    match kind {
        "primitive" => format!("paints with low-level painter primitives ({n}x)"),
        "text" => format!("lays out glyphs by hand ({n}x)"),
        "shadow" => format!("declares its own Painter/Brush type ({n}x)"),
        _ => format!("defines a painted component ({n} type(s) with paint code)"),
    }
}

fn problems(found: &Found, listed: &BTreeMap<(String, String), usize>) -> Vec<String> {
    let mut issues = Vec::new();

    for (path, kinds) in found {
        for (kind, count) in kinds {
            let allowed = listed
                .get(&(path.clone(), (*kind).to_string()))
                .copied()
                .unwrap_or(0);

            if *count > allowed {
                issues.push(format!(
                    concat!(
                        "{}: {}; allowed {}. UI components live in {}: ",
                        "reuse a widget (`just ui-catalog`) or add the widget there"
                    ),
                    path,
                    message(kind, *count),
                    allowed,
                    HOME
                ));
            }
        }
    }

    for ((path, kind), count) in listed {
        let have = found
            .get(path)
            .and_then(|kinds| kinds.get(kind.as_str()))
            .copied()
            .unwrap_or(0);

        if have < *count {
            issues.push(format!(
                "{path}: {kind} baseline is stale (now {have}, listed {count}); \
                 lower or remove it in {BASELINE}"
            ));
        }
    }

    issues
}

/// Follow the facade's widget exports. The family owns each public name and its docs.
fn widget_source(root: &std::path::Path) -> Result<String> {
    let read = |dir: &std::path::Path| {
        let path = dir.join("src/widgets/mod.rs");
        std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
    };
    let facade = read(root)?;
    let mut source = String::new();
    for line in facade.lines() {
        if let Some(family) = line
            .strip_prefix("pub use stilra_ui_")
            .and_then(|path| path.strip_suffix("::widgets::*;"))
        {
            source.push_str(&read(&root.join(family))?);
        } else {
            source.push_str(line);
        }

        source.push('\n');
    }
    Ok(source)
}

/// Print the exported widgets with their one-line docs from widgets/mod.rs: each run of `///`
/// lines, optional attributes, then `pub use path::{names};`.
fn catalog() -> Result<()> {
    let text = widget_source(&repo::root().join("libs/toolkit/ui"))?;
    let mut doc: Vec<&str> = Vec::new();

    let mut lines = text.lines().peekable();

    while let Some(line) = lines.next() {
        if let Some(text) = line.strip_prefix("///") {
            doc.push(text.trim());
            continue;
        }

        if doc.is_empty() || line.starts_with("#[") {
            if !line.starts_with("#[") {
                doc.clear();
            }

            continue;
        }

        if let Some(rest) = line.strip_prefix("pub use ") {
            let mut statement = rest.to_string();

            while !statement.contains(';') {
                let Some(next) = lines.next() else { break };

                statement.push(' ');
                statement.push_str(next);
            }

            let path = statement.split(';').next().unwrap_or("");
            let names = path
                .split_once("::")
                .map_or("", |(_, tail)| tail)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");

            println!(
                "{}\n    {}",
                doc.join(" "),
                names.trim_matches(|c| c == '{' || c == '}' || c == ' ')
            );
        }

        doc.clear();
    }

    Ok(())
}

pub fn check() -> Result<()> {
    let issues = problems(&scan()?, &baseline()?);

    if issues.is_empty() {
        return Ok(());
    }

    Err(issues
        .iter()
        .map(|issue| format!("ui home: {issue}"))
        .collect::<Vec<_>>()
        .join("\n"))
}

pub fn run(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--catalog") {
        return finish(catalog());
    }

    finish(check())
}

#[cfg(test)]
mod tests {
    use super::{inspect, is_test};

    #[test]
    fn counts_primitives_and_painted_components() {
        let source = concat!(
            "struct Chip { hovered: bool }\n",
            "impl Chip { fn paint(&self, brush: &mut Brush) { painter.fill(1); } }\n"
        );
        let found = inspect(source);

        assert_eq!(found.get("primitive"), Some(&1));
        assert_eq!(found.get("component"), Some(&1));
        assert!(inspect("fn thin(brush: &Brush) { brush.label(); }").is_empty());
    }

    #[test]
    fn catalog_follows_public_widget_families_and_rejects_missing_sources() {
        let dir = crate::common::testing::TempDir::new("widgets");
        dir.write(
            "src/widgets/mod.rs",
            "pub use stilra_ui_dialogs::widgets::*;\npub use menu::Menu;\n",
        );
        assert!(super::widget_source(dir.path()).is_err());
        dir.write("dialogs/src/widgets/mod.rs", "pub use modal::Modal;\n");
        let text = super::widget_source(dir.path()).unwrap();
        assert!(text.contains("pub use modal::Modal;"));
        assert!(text.contains("pub use menu::Menu;"));
    }

    #[test]
    fn test_files_are_exempt() {
        assert!(is_test("packages/a/b/tests/x.rs"));
        assert!(is_test("packages/a/b/src/test_support.rs"));
        assert!(is_test("packages/a/b/src/panel_tests.rs"));
        assert!(!is_test("packages/a/b/src/panel.rs"));
    }
}
