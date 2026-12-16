//! ctx query commands: find, show, outline. Each returns text and an exit code.
//!
//! Every symbol line carries `path:start-end`, so the authoritative source is one
//! `tools/scripts/dev/read path:start-end` (or `ctx show`) away.

use super::ctx_history::CoChange;
use super::ctx_index::View;
use super::ctx_rank::rank;
use super::ctx_walk::Item;
use std::collections::HashMap;

const SIG: usize = 96;
const DOC: usize = 64;
const PER_FILE: usize = 2;

pub fn short(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(width - 1).collect::<String>())
    }
}

pub fn qualified(item: &Item) -> String {
    if !item.parent.is_empty() && item.kind != "impl" && !item.kind.starts_with('h') {
        format!("{}::{}", item.parent, item.name)
    } else {
        item.name.clone()
    }
}

pub fn symbol_line(item: &Item, indent: &str) -> String {
    let sig = short(
        if item.sig.is_empty() {
            &item.name
        } else {
            &item.sig
        },
        SIG,
    );

    let doc = if item.doc.is_empty() {
        String::new()
    } else {
        format!(" · {}", short(&item.doc, DOC))
    };

    format!("{indent}{}-{} {sig}{doc}", item.line, item.end)
}

pub fn find(view: &View, text: &str, history: Option<&CoChange>, limit: usize) -> String {
    let (files, symbols) = rank(view, text, history, limit);

    if files.is_empty() {
        return "no matches".to_string();
    }

    let mut by_file: HashMap<usize, Vec<&Item>> = HashMap::new();
    let mut rest: Vec<(usize, &Item)> = Vec::new();
    let top: Vec<usize> = files.iter().take(limit).map(|f| f.0).collect();

    for &(fid, index, _) in symbols.iter().take(limit * 6) {
        let item = &view.items(fid)[index];

        // perf-ok: small bounded `top`; linear scan beats building an index
        if top.contains(&fid) {
            let slot = by_file.entry(fid).or_default();

            if slot.len() < PER_FILE && item.kind != "impl" {
                slot.push(item);
            }
        } else if rest.len() < 5 && item.kind != "impl" {
            rest.push((fid, item));
        }
    }

    let mut lines = Vec::new();

    for &fid in &top {
        let path = &view.paths[fid];
        let crate_name = view
            .crate_of(path)
            .map_or(String::new(), |c| format!(" {c}"));
        lines.push(format!("{path} {}L{crate_name}", view.lines(fid)));
        lines.extend(
            by_file
                .get(&fid)
                .into_iter()
                .flatten()
                .map(|i| symbol_line(i, "  ")),
        );
    }

    if !rest.is_empty() {
        lines.push("other symbols:".to_string());
        lines.extend(
            rest.iter()
                .map(|(fid, item)| format!("  {}:{}", view.paths[*fid], symbol_line(item, ""))),
        );
    }

    lines.join("\n")
}

pub fn show(view: &View, name: &str) -> (String, i32) {
    const MAX_LINES: usize = 160;
    let found = view.find_symbol(name);

    if found.is_empty() {
        return (format!("no symbol '{name}'; try `ctx find {name}`"), 1);
    }

    let mut out = Vec::new();

    for &(fid, index) in found.iter().take(3) {
        let (path, item) = (&view.paths[fid], &view.items(fid)[index]);
        let text = view.text_of(path);
        let lines: Vec<&str> = text.lines().collect();
        let end = item.end.min(item.start + MAX_LINES - 1);
        let crate_name = view.crate_of(path).unwrap_or("");
        out.push(
            format!("== {path}:{}-{} {crate_name}", item.start, item.end)
                .trim_end()
                .to_string(),
        );

        for n in item.start..=end.min(lines.len()) {
            out.push(format!("{n:>5}  {}", lines[n - 1]));
        }

        if item.end > end {
            out.push(format!(
                "  … {} more lines: tools/scripts/dev/read {path}:{}-{}",
                item.end - end,
                end + 1,
                item.end
            ));
        }

        out.extend(neighbours(view, fid, index, &lines));
    }

    if found.len() > 3 {
        let more: Vec<String> = found[3..found.len().min(8)]
            .iter()
            .map(|&(f, i)| format!("{}:{}", view.paths[f], view.items(f)[i].line))
            .collect();
        out.push(format!(
            "+{} more definitions: {}",
            found.len() - 3,
            more.join(", ")
        ));
    }

    (out.join("\n"), 0)
}

/// Called names: words of at least three characters followed by `(`, `::`, `{` or `!`.
fn called_names(body: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut word = String::new();
    let chars: Vec<char> = body.chars().chain([' ']).collect();

    for (at, &c) in chars.iter().enumerate() {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }

        let valid = word.chars().count() >= 3
            && word
                .chars()
                .next()
                .is_some_and(|f| f.is_ascii_alphabetic() || f == '_');
        let after: String = chars[at..]
            .iter()
            .skip_while(|c| c.is_whitespace())
            .take(2)
            .collect();
        let follows = after.starts_with(['(', '{', '!']) || after == "::";

        // perf-ok: small bounded `names`; linear scan beats building an index
        if valid && follows && !names.contains(&word) {
            names.push(word.clone());
        }

        word.clear();
    }

    names
}

fn neighbours(view: &View, fid: usize, index: usize, lines: &[&str]) -> Vec<String> {
    let items = view.items(fid);
    let item = &items[index];
    let mut out = Vec::new();

    if let Some(owner) = items.iter().find(|x| {
        x.name == item.parent
            && ["impl", "trait", "mod", "class"].contains(&x.kind.as_str())
            && x.start <= item.line
            && item.line <= x.end
    }) {
        out.push(format!("in: {} {}", owner.line, short(&owner.sig, SIG)));
    }

    let siblings: Vec<&Item> = items
        .iter()
        .enumerate()
        .filter(|(i, x)| {
            *i != index && x.parent == item.parent && x.kind != "impl" && x.name != item.name
        })
        .map(|(_, x)| x)
        .take(10)
        .collect();

    if !siblings.is_empty() {
        out.push("siblings:".to_string());
        out.extend(siblings.iter().map(|x| symbol_line(x, "  ")));
    }

    let body = lines
        .get(item.line..item.end.min(lines.len()))
        .unwrap_or(&[])
        .join(" ");
    let mut called = Vec::new();
    let home = view.crate_of(&view.paths[fid]);

    for ident in called_names(&body) {
        if ident == item.name || called.len() >= 8 {
            continue;
        }

        let mut defs = view.find_symbol(&ident);
        defs.sort_by_cached_key(|&(d, i)| (d != fid, view.crate_of(&view.paths[d]) != home, d, i));

        if let Some(&(dfid, dindex)) = defs.first() {
            let target = &view.items(dfid)[dindex];

            if target.kind != "impl" && target.kind != "mod" {
                called.push(format!(
                    "  {}:{} {}",
                    view.paths[dfid],
                    target.line,
                    short(&target.sig, SIG)
                ));
            }
        }
    }

    if !called.is_empty() {
        out.push("uses:".to_string());
        out.extend(called);
    }

    out
}

pub fn outline(view: &View, target: &str, limit: usize) -> (String, i32) {
    let mut fids: Vec<usize> = view.fid.get(target).copied().into_iter().collect();

    if fids.is_empty() {
        let prefix = format!(
            "{}/",
            view.crate_named(target).map_or(target, |c| c.dir.as_str())
        );
        fids = (0..view.paths.len())
            .filter(|&f| view.paths[f].starts_with(&prefix))
            .collect();
    }

    if fids.is_empty() {
        return (format!("no indexed file, directory or crate '{target}'"), 1);
    }

    let (mut out, mut used) = (Vec::new(), 0);
    let whole = fids.len() == 1;

    for (position, &fid) in fids.iter().enumerate() {
        let mut rows = vec![format!("{} {}L", view.paths[fid], view.lines(fid))];

        for item in view.items(fid) {
            let private = ["fn", "struct", "enum", "const", "static", "type", "trait"]
                .iter()
                .any(|p| item.sig.starts_with(p));
            let public = item.sig.starts_with("pub") || !private;

            if whole || (public && !item.test && item.kind != "impl") {
                rows.push(symbol_line(
                    item,
                    if item.parent.is_empty() { "  " } else { "    " },
                ));
            }
        }

        let block = rows.join("\n");

        if used + block.chars().count() > limit {
            out.push(format!(
                "… {} more files: `ctx outline <file>`",
                fids.len() - position
            ));
            break;
        }

        used += block.chars().count() + 1;
        out.push(block);
    }

    (out.join("\n"), 0)
}

/// The smallest non-impl item whose span holds `line`.
pub fn enclosing(items: &[Item], line: usize) -> Option<&Item> {
    let mut best: Option<&Item> = None;

    for item in items {
        if item.start <= line
            && line <= item.end
            && item.kind != "impl"
            && best.is_none_or(|b| item.end - item.start < b.end - b.start)
        {
            best = Some(item);
        }
    }

    best
}
