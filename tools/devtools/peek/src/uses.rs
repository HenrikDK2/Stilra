//! `uses`: the lines that name an identifier, outside comments and strings.

use crate::files::{has_word, scan_tree, short};
use crate::items::{Item, items_of};
use crate::lex::{Kind, Token, lex};
use crate::symbol::Query;

const MAX_ROWS: usize = 40;
const PER_FILE: usize = 6;
const MAX_CUT_FILES: usize = 8;
const WIDTH: usize = 90;

struct Hits {
    path: String,
    /// (line, is a definition, trimmed text).
    rows: Vec<(usize, bool, String)>,
}

/// Whether this token names the query. A `{name}` inside a format string counts.
fn names(tokens: &[Token], at: usize, query: &Query) -> bool {
    let token = tokens[at];
    if token.kind == Kind::Str {
        let plain = format!("{{{}}}", query.name);
        let formatted = format!("{{{}:", query.name);
        return token.text.contains(&plain) || token.text.contains(&formatted);
    }
    if token.kind != Kind::Ident || token.text != query.name {
        return false;
    }
    // With `Type::name`, another explicit qualifier is a different item.
    let Some(parent) = query.parent else {
        return true;
    };
    let qualified = at >= 2 && tokens[at - 1].text == "::" && tokens[at - 2].kind == Kind::Ident;
    !qualified || [parent, "Self"].contains(&tokens[at - 2].text)
}

fn hits(path: &str, text: &str, query: &Query) -> Option<Hits> {
    let tokens = lex(text);
    let mut lines: Vec<usize> = (0..tokens.len())
        .filter(|&at| names(&tokens, at, query))
        .map(|at| tokens[at].line)
        .collect();
    lines.dedup();
    if lines.is_empty() {
        return None;
    }
    let defined: std::collections::HashSet<usize> = items_of(text, &tokens)
        .iter()
        .filter(|i: &&Item| i.name == query.name && i.kind != "impl")
        .filter(|i| query.parent.is_none_or(|p| i.parent == p))
        .map(|i| i.line)
        .collect();
    let source: Vec<&str> = text.lines().collect();
    let rows = lines
        .into_iter()
        .map(|line| {
            let code = source.get(line - 1).map_or("", |l| l.trim());
            (line, defined.contains(&line), short(code, WIDTH))
        })
        .collect();
    Some(Hits {
        path: path.to_string(),
        rows,
    })
}

fn render(found: &[Hits]) -> String {
    let total: usize = found.iter().map(|h| h.rows.len()).sum();
    let mut out = Vec::new();
    for hit in found {
        for (line, _, code) in hit.rows.iter().filter(|r| r.1) {
            out.push(format!("def {}:{line} {code}", hit.path));
        }
    }
    let mut cut: Vec<(usize, &str)> = Vec::new();
    for hit in found {
        let uses: Vec<_> = hit.rows.iter().filter(|r| !r.1).collect();
        let room = MAX_ROWS.saturating_sub(out.len()).min(PER_FILE);
        for (line, _, code) in uses.iter().take(room) {
            out.push(format!("{}:{line} {code}", hit.path));
        }
        if uses.len() > room {
            cut.push((uses.len() - room, &hit.path));
        }
    }
    if !cut.is_empty() {
        let missing: usize = cut.iter().map(|c| c.0).sum();
        cut.sort_by_key(|c| std::cmp::Reverse(c.0));
        let mut names: Vec<String> = cut
            .iter()
            .take(MAX_CUT_FILES)
            .map(|(count, path)| format!("{path}({count})"))
            .collect();
        if cut.len() > MAX_CUT_FILES {
            names.push(format!("and {} more files", cut.len() - MAX_CUT_FILES));
        }
        out.push(format!(
            "cut: {missing} of {total} lines: {}",
            names.join(" ")
        ));
    }
    out.join("\n")
}

/// Print where `spec` is used. Matches by name; types are not resolved.
pub fn uses(spec: &str) -> Result<(String, u8), String> {
    let query = Query::parse(spec);
    let found = scan_tree(
        &[":/*.rs"],
        |path| query.file.is_none_or(|f| path.ends_with(f)),
        |path, text| {
            has_word(&text, query.name)
                .then(|| hits(path, &text, &query))
                .flatten()
        },
    )?;
    if found.is_empty() {
        return Ok((format!("no uses of '{spec}'"), 1));
    }
    Ok((render(&found), 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(source: &str, spec: &str) -> Vec<(usize, bool)> {
        hits("a.rs", source, &Query::parse(spec)).map_or_else(Vec::new, |h| {
            h.rows.into_iter().map(|r| (r.0, r.1)).collect()
        })
    }

    #[test]
    fn skips_comments_and_strings_but_not_format_arguments() {
        let source =
            "fn step() {}\n// step\nfn a() { \"step\"; step() }\nfn b() { print!(\"{step:?}\") }\n";
        assert_eq!(lines(source, "step"), [(1, true), (3, false), (4, false)]);
    }

    #[test]
    fn a_qualifier_excludes_other_types() {
        let source = "A::new();\nB::new();\nSelf::new();\nx.new();\n";
        assert_eq!(
            lines(source, "A::new"),
            [(1, false), (3, false), (4, false)]
        );
    }
}
