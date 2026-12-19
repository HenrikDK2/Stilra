//! `find`: symbols and headings ranked by how well they match the terms.
//!
//! When no single symbol matches every term, lines holding all of them are listed too.

use crate::files::{scan_tree, short};
use crate::items::{Item, items};
use crate::markdown::headings;
use std::cmp::Reverse;
use std::path::Path;

const MAX_SYMBOLS: usize = 12;
const MAX_TEXT: usize = 8;
const WIDTH: usize = 90;

struct Match {
    matched: usize,
    score: usize,
    test: bool,
    row: String,
}

#[derive(Default)]
struct FileHits {
    symbols: Vec<Match>,
    text: Vec<String>,
}

/// `step_world` and `StepWorld` both become `["step", "world"]`.
fn words(name: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut was_lower = false;
    for ch in name.chars() {
        if (ch.is_uppercase() && was_lower) || !ch.is_alphanumeric() {
            out.push(String::new());
        }
        was_lower = ch.is_lowercase() || ch.is_numeric();
        if ch.is_alphanumeric()
            && let Some(word) = out.last_mut()
        {
            word.extend(ch.to_lowercase());
        }
    }
    out.retain(|w| !w.is_empty());
    out
}

/// Score of one candidate, or `None` when nothing but the path matches.
fn score(name: &str, context: &str, path: &str, terms: &[String]) -> Option<(usize, usize)> {
    let parts = words(name);
    let (name, context) = (name.to_lowercase(), context.to_lowercase());
    let path = path.to_lowercase();
    let (mut matched, mut total, mut own) = (0, 0, false);
    for term in terms {
        let points = if parts.iter().any(|w| w == term) || name == *term {
            8
        } else if name.contains(term) {
            5
        } else if context.contains(term) {
            2
        } else {
            usize::from(path.contains(term))
        };
        own |= points > 1;
        matched += usize::from(points > 0);
        total += points;
    }
    let whole = if name == terms.join("_") { 10 } else { 0 };
    own.then_some((matched, total + whole))
}

fn symbol_match(path: &str, item: &Item, terms: &[String]) -> Option<Match> {
    let context = format!("{} {}", item.parent, item.doc);
    let (matched, score) = score(&item.name, &context, path, terms)?;
    let sig = short(&item.sig, WIDTH);
    Some(Match {
        matched,
        score,
        test: item.test,
        row: format!("{path}:{}-{} {sig}", item.start, item.end),
    })
}

fn symbols(path: &str, text: &str, terms: &[String]) -> Vec<Match> {
    if Path::new(path).extension().is_some_and(|e| e == "md") {
        return headings(text)
            .into_iter()
            .filter_map(|h| {
                let (matched, score) = score(&h.title, "", path, terms)?;
                Some(Match {
                    matched,
                    score,
                    test: false,
                    row: format!("{path}:{}-{} {}", h.line, h.end, short(&h.title, WIDTH)),
                })
            })
            .collect();
    }
    items(text)
        .iter()
        .filter(|i| i.kind != "impl")
        .filter_map(|i| symbol_match(path, i, terms))
        .collect()
}

fn file_hits(path: &str, text: &str, terms: &[String]) -> Option<FileHits> {
    let lower = text.to_ascii_lowercase();
    if !terms.iter().any(|t| lower.contains(t)) {
        return None;
    }
    let all_text = terms.iter().all(|t| lower.contains(t));
    let found = lower
        .lines()
        .zip(text.lines())
        .enumerate()
        .filter(|(_, (low, _))| all_text && terms.iter().all(|t| low.contains(t)))
        .map(|(at, (_, line))| format!("{path}:{} {}", at + 1, short(line.trim(), WIDTH)))
        .take(MAX_TEXT)
        .collect();
    Some(FileHits {
        symbols: symbols(path, text, terms),
        text: found,
    })
}

fn render(found: Vec<FileHits>, terms: &[String]) -> String {
    let mut ranked: Vec<Match> = Vec::new();
    let mut text = Vec::new();
    for hit in found {
        ranked.extend(hit.symbols);
        text.extend(hit.text);
    }
    ranked.sort_by_key(|m| (Reverse(m.matched), m.test, Reverse(m.score), m.row.len()));
    let complete = ranked.first().is_some_and(|m| m.matched == terms.len());
    let mut out: Vec<String> = ranked
        .iter()
        .take(MAX_SYMBOLS)
        .map(|m| m.row.clone())
        .collect();
    if ranked.len() > MAX_SYMBOLS {
        let cut = ranked.len() - MAX_SYMBOLS;
        out.push(format!("cut: {cut} weaker symbol matches; add a term"));
    }
    if !complete && !text.is_empty() {
        out.push("lines with every term:".to_string());
        out.extend(text.iter().take(MAX_TEXT).cloned());
        if text.len() > MAX_TEXT {
            out.push("cut: more lines; search them with rg".to_string());
        }
    }
    out.join("\n")
}

/// Rank symbols and headings against `terms`.
pub fn find(terms: &[String]) -> Result<(String, u8), String> {
    let terms: Vec<String> = terms
        .iter()
        .flat_map(|t| t.split_whitespace())
        .map(str::to_ascii_lowercase)
        .collect();
    if terms.is_empty() {
        return Err("find needs at least one term".to_string());
    }
    let found = scan_tree(
        &[":/*.rs", ":/*.md"],
        |_| true,
        |path, text| file_hits(path, &text, &terms),
    )?;
    let out = render(found, &terms);
    if out.is_empty() {
        return Ok((format!("no match for '{}'", terms.join(" ")), 1));
    }
    Ok((out, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_split_into_words() {
        assert_eq!(words("step_world"), ["step", "world"]);
        assert_eq!(words("StepWorld2"), ["step", "world2"]);
    }

    #[test]
    fn path_alone_does_not_match() {
        let terms = ["world".to_string()];
        assert_eq!(score("run", "", "world/a.rs", &terms), None);
        assert!(score("World", "", "a.rs", &terms).is_some());
    }
}
