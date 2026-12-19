//! `outline`: the items of a file, or the public items of a directory, with their line spans.

use crate::files::{list, read, scan, short};
use crate::items::{Item, items};
use crate::markdown::headings;
use std::path::Path;

const WIDTH: usize = 100;
const MAX_ROWS: usize = 200;
const DIR_BYTES: usize = 6000;

fn row(item: &Item) -> String {
    let indent = if item.parent.is_empty() { "  " } else { "    " };
    let sig = short(&item.sig, WIDTH);
    format!("{indent}{}-{} {sig}", item.start, item.end)
}

/// Rows of one Rust file; a test module shows as one line.
fn rust_rows(found: &[Item]) -> Vec<String> {
    let mut rows = Vec::new();
    let mut hidden_to = 0;
    for item in found {
        if item.line <= hidden_to {
            continue;
        }
        if item.test && item.kind == "mod" {
            hidden_to = item.end;
            let inside = found
                .iter()
                .filter(|i| i.line > item.line && i.line <= item.end)
                .count();
            rows.push(format!("{} ({inside} items hidden)", row(item)));
        } else {
            rows.push(row(item));
        }
    }
    rows
}

fn markdown_rows(text: &str) -> Vec<String> {
    headings(text)
        .iter()
        .map(|h| {
            let indent = "  ".repeat(h.level);
            format!("{indent}{}-{} {}", h.line, h.end, short(&h.title, WIDTH))
        })
        .collect()
}

fn file(path: &str) -> Result<(String, u8), String> {
    let text = read(path)?.ok_or_else(|| format!("no file {path}"))?;
    let kind = Path::new(path).extension().and_then(|e| e.to_str());
    let mut rows = match kind {
        Some("rs") => rust_rows(&items(&text)),
        Some("md") => markdown_rows(&text),
        _ => return Err(format!("{path}: outline reads .rs and .md files")),
    };
    let total = rows.len();
    if total > MAX_ROWS {
        rows.truncate(MAX_ROWS);
        rows.push(format!(
            "cut: {} more items; use `peek find` or `peek symbol`",
            total - MAX_ROWS
        ));
    }
    let count = text.lines().count();
    let mut out = vec![format!("{path} ({count} lines)")];
    out.append(&mut rows);
    Ok((out.join("\n"), 0))
}

fn is_public(item: &Item) -> bool {
    item.sig.starts_with("pub") || item.kind == "macro_rules"
}

fn dir_block(path: &str, text: &str) -> Option<String> {
    let rows: Vec<String> = items(text)
        .iter()
        .filter(|i| !i.test && is_public(i))
        .map(row)
        .collect();
    (!rows.is_empty()).then(|| format!("{path}\n{}", rows.join("\n")))
}

fn directory(dir: &str) -> Result<(String, u8), String> {
    let spec = format!("{dir}/*.rs");
    let paths = list(&[&spec])?;
    if paths.is_empty() {
        return Ok((format!("no Rust files under {dir}"), 1));
    }
    let blocks = scan(&paths, |path, text| dir_block(path, &text))?;
    let mut out: Vec<&str> = Vec::new();
    let mut used = 0;
    for block in &blocks {
        if used + block.len() > DIR_BYTES && !out.is_empty() {
            break;
        }
        used += block.len();
        out.push(block);
    }
    let mut out = out.join("\n");
    let shown = out.lines().filter(|l| !l.starts_with(' ')).count();
    if blocks.is_empty() {
        out = format!("no public items in {} files under {dir}", paths.len());
    } else if shown < blocks.len() {
        let rest = blocks.len() - shown;
        out = format!(
            "{out}\ncut: {rest} more files with public items; outline a file or subdirectory"
        );
    }
    Ok((out, 0))
}

/// Outline `target`, a file or a directory.
pub fn outline(target: &str) -> Result<(String, u8), String> {
    let trimmed = target.trim_end_matches('/');
    if Path::new(trimmed).is_dir() {
        directory(trimmed)
    } else {
        file(target)
    }
}
