//! `ctx impact`: what a change to a symbol or file reaches, from the index alone.
//!
//! Symbol: its definitions, then every reference site resolved to the enclosing item, split into
//! code and tests and restricted to crates that can see the definition (the defining crate and its
//! reverse dependencies). File: the names it defines that other files use, its reverse crate
//! dependencies and git co-change partners. Both end with the crates to test.

use super::ctx_cmds::{enclosing, qualified, short};
use super::ctx_history::CoChange;
use super::ctx_index::View;
use super::ctx_walk::Item;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

const MAX_SITES: usize = 24;

fn reverse_deps(view: &View, names: &BTreeSet<String>) -> BTreeSet<String> {
    let mut closure = names.clone();
    let mut grown = true;

    while grown {
        grown = false;

        for krate in &view.crates {
            if !closure.contains(&krate.name) && krate.deps.iter().any(|d| closure.contains(d)) {
                closure.insert(krate.name.clone());
                grown = true;
            }
        }
    }

    closure
}

fn is_test(path: &str, item: Option<&Item>) -> bool {
    item.is_some_and(|i| i.test)
        || path.contains("/tests/")
        || path
            .rsplit('/')
            .next()
            .is_some_and(|n| n.starts_with("test"))
}

/// Whether `line` names `word` as a whole word.
fn has_word(line: &str, word: &str) -> bool {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';

    line.match_indices(word).any(|(at, _)| {
        !line[..at].chars().next_back().is_some_and(is_word)
            && !line[at + word.len()..].chars().next().is_some_and(is_word)
    })
}

type Site<'a> = (String, usize, Option<&'a Item>);

/// Lines naming `name` as a word outside its definition line.
fn sites<'a>(view: &'a View, name: &str, defs: &[usize]) -> Vec<Site<'a>> {
    let crates: BTreeSet<String> = defs
        .iter()
        .filter_map(|&f| view.crate_of(&view.paths[f]).map(str::to_string))
        .collect();
    let visible = reverse_deps(view, &crates);
    let mut found = Vec::new();

    for &fid in &*view.referencing(name) {
        let path = &view.paths[fid];

        if path.ends_with(".rs") && view.crate_of(path).is_some_and(|c| !visible.contains(c)) {
            continue;
        }

        let items = view.items(fid);

        for (at, text) in view.text_of(path).lines().enumerate() {
            let number = at + 1;
            let stripped = text.trim_start();
            let comment =
                (stripped.starts_with("//") || stripped.starts_with('#')) && !path.ends_with(".rs");

            if !has_word(text, name) || comment {
                continue;
            }

            let item = enclosing(items, number);

            if item.is_some_and(|i| i.name == name && i.line == number) {
                continue;
            }

            found.push((path.clone(), number, item));
        }
    }

    found
}

fn checks(view: &View, paths: &BTreeSet<String>) -> Vec<String> {
    let crates: BTreeSet<&str> = paths.iter().filter_map(|p| view.crate_of(p)).collect();

    if crates.is_empty() {
        return Vec::new();
    }

    let flags: Vec<String> = crates.iter().map(|c| format!("-p {c}")).collect();

    vec![format!("test-crates {}", flags.join(" "))]
}

fn symbol_impact(view: &View, name: &str) -> Option<Vec<String>> {
    let defs = view.find_symbol(name);

    if defs.is_empty() {
        return None;
    }

    let leaf = name.rsplit("::").next().unwrap_or(name);
    let leaf = leaf.rsplit(':').next().unwrap_or(leaf);
    let mut out = vec!["defined:".to_string()];

    for &(fid, index) in defs.iter().take(6) {
        let item = &view.items(fid)[index];
        out.push(format!(
            "  {}:{} {}",
            view.paths[fid],
            item.line,
            short(&item.sig, 96)
        ));
    }

    let def_fids: Vec<usize> = defs.iter().map(|d| d.0).collect();
    let found = sites(view, leaf, &def_fids);
    let mut groups: [BTreeMap<(String, String), Vec<usize>>; 2] = Default::default();

    for (path, line, item) in &found {
        let owner = item.map_or_else(|| "<top level>".to_string(), qualified);
        groups[usize::from(is_test(path, *item))]
            .entry((path.clone(), owner))
            .or_default()
            .push(*line);
    }

    for (title, group) in ["callers", "tests"].iter().zip(&groups) {
        let files: BTreeSet<&String> = group.keys().map(|(p, _)| p).collect();
        out.push(format!(
            "{title} ({} items in {} files):",
            group.len(),
            files.len()
        ));

        for ((path, owner), lines) in group.iter().take(MAX_SITES) {
            let more = if lines.len() > 1 {
                format!(" (+{})", lines.len() - 1)
            } else {
                String::new()
            };
            out.push(format!("  {path}:{} {owner}{more}", lines[0]));
        }

        if group.len() > MAX_SITES {
            out.push(format!("  … {} more", group.len() - MAX_SITES));
        }
    }

    let touched: BTreeSet<String> = defs
        .iter()
        .map(|&(f, _)| view.paths[f].clone())
        .chain(found.iter().map(|s| s.0.clone()))
        .collect();
    out.extend(checks(view, &touched));

    Some(out)
}

fn file_impact(view: &View, path: &str, history: Option<&CoChange>) -> Vec<String> {
    let fid = view.fid[path];
    let crate_name = view.crate_of(path);
    let mut out = vec![
        format!("{path} {}L {}", view.lines(fid), crate_name.unwrap_or(""))
            .trim_end()
            .to_string(),
    ];
    let mut users: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    // A Python module is used only where its module name appears; a Rust file only from
    // crates that can see it.
    let file_name = path.rsplit('/').next().unwrap_or(path);
    let stem = file_name.rsplit_once('.').map_or(file_name, |(s, _)| s);
    let allowed: Option<HashSet<usize>> = path
        .ends_with(".py")
        .then(|| view.referencing(stem).iter().copied().collect());
    let own: BTreeSet<String> = crate_name.map(str::to_string).into_iter().collect();
    let visible = crate_name.map(|_| reverse_deps(view, &own));

    for item in view.items(fid) {
        if item.kind == "impl" || item.kind == "mod" || item.test || item.name.chars().count() < 4 {
            continue;
        }

        for &other in &*view.referencing(&item.name) {
            let opath = &view.paths[other];

            if other == fid || allowed.as_ref().is_some_and(|a| !a.contains(&other)) {
                continue;
            }

            let hidden = visible.as_ref().is_some_and(|v| {
                opath.ends_with(".rs") && view.crate_of(opath).is_none_or(|c| !v.contains(c))
            });

            if !hidden {
                users.entry(opath).or_default().insert(&item.name);
            }
        }
    }

    let mut ranked: Vec<_> = users.into_iter().collect();
    ranked.sort_unstable_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(b.0)));
    out.push(format!("used by ({} files):", ranked.len()));

    for (user, names) in ranked.iter().take(MAX_SITES) {
        let names: Vec<&str> = names.iter().copied().take(6).collect();
        out.push(format!("  {user}: {}", names.join(" ")));
    }

    if let Some(visible) = &visible {
        let dependents: Vec<&String> = visible
            .iter()
            .filter(|c| Some(c.as_str()) != crate_name)
            .collect();
        let shown: Vec<&str> = dependents.iter().take(20).map(|c| c.as_str()).collect();
        out.push(format!(
            "dependent crates ({}): {}",
            dependents.len(),
            shown.join(" ")
        ));
    }

    if let Some(history) = history {
        let partners: Vec<String> = history
            .neighbours(path, 8)
            .into_iter()
            .filter(|(p, _)| view.fid.contains_key(p))
            .map(|(p, c)| format!("{p} {:.0}%", c * 100.0))
            .collect();
        out.push(format!(
            "co-changes with: {}",
            if partners.is_empty() {
                "none".to_string()
            } else {
                partners.join(", ")
            }
        ));
    }

    out.extend(checks(view, &BTreeSet::from([path.to_string()])));

    out
}

pub fn impact(view: &View, target: &str, history: Option<&CoChange>) -> (String, i32) {
    if view.fid.contains_key(target) {
        return (file_impact(view, target, history).join("\n"), 0);
    }

    match symbol_impact(view, target) {
        Some(lines) => (lines.join("\n"), 0),
        None => (
            format!("no symbol or file '{target}'; try `ctx find {target}`"),
            1,
        ),
    }
}
