//! `ctx pack`: the most useful code for a task under a token budget, chosen greedily.
//!
//! Candidates come from `ctx_rank::rank`: symbol bodies, symbol references (`path:start-end` plus
//! signature) and file headers. Each has a cost (estimated tokens) and a gain:
//!
//!     gain = relevance x (FLOOR + (1 - FLOOR) x share of query terms it newly covers)
//!                      x DECAY ^ (units already taken from the same file)
//!
//! The loop takes the best gain per token that still fits, so a long body whose terms are already
//! covered loses to a one-line reference: the reference costs a few tokens and the body stays one
//! `ctx show` away. Deterministic: ties break on path and line.

use super::ctx_cmds::short;
use super::ctx_history::CoChange;
use super::ctx_index::View;
use super::ctx_rank::{Files, Symbols, rank};
use super::ctx_terms::{query_terms, split, tokens_of};
use std::collections::{BTreeSet, HashMap, HashSet};

const FLOOR: f64 = 0.35;
const DECAY: f64 = 0.6;
const REF_SHARE: f64 = 0.3;
const MAX_BODY: usize = 80;
const CANDIDATES: usize = 24;

#[derive(Clone, PartialEq)]
pub struct Unit {
    pub kind: &'static str,
    pub key: (String, usize),
    pub text: String,
    pub rel: f64,
    covers: BTreeSet<String>,
    pub path: String,
}

fn covering(text: &str, terms: &[String]) -> BTreeSet<String> {
    split(text)
        .into_iter()
        .filter(|w| terms.contains(w))
        .collect()
}

fn candidates(view: &View, files: &Files, symbols: &Symbols, terms: &[String]) -> Vec<Unit> {
    let top = symbols.first().map_or(1.0, |s| s.2);
    let mut units = Vec::new();

    for &(fid, index, score) in symbols.iter().take(CANDIDATES) {
        let (path, item) = (&view.paths[fid], &view.items(fid)[index]);

        if item.kind == "impl" || item.kind == "mod" {
            continue;
        }

        let rel = score / top;

        let signature = if item.sig.is_empty() {
            &item.name
        } else {
            &item.sig
        };
        units.push(Unit {
            kind: "ref",
            key: (path.clone(), item.line),
            text: format!(
                "{path}:{}-{} {}",
                item.start,
                item.end,
                short(signature, 110)
            ),
            rel: rel * REF_SHARE,
            covers: covering(
                &format!("{} {} {}", item.name, item.parent, item.doc),
                terms,
            ),
            path: path.clone(),
        });

        if item.end - item.start < MAX_BODY {
            let text = view.text_of(path);
            let mut rows = vec![format!("== {path}:{}-{}", item.start, item.end)];
            rows.extend(
                text.lines()
                    .enumerate()
                    .skip(item.start - 1)
                    .take(item.end + 1 - item.start)
                    .map(|(n, line)| format!("{:>5}  {line}", n + 1)),
            );
            let body = rows.join("\n");
            units.push(Unit {
                kind: "body",
                key: (path.clone(), item.line),
                covers: covering(&body, terms),
                text: body,
                rel,
                path: path.clone(),
            });
        }
    }

    let ftop = files.first().map_or(1.0, |f| f.1);

    for &(fid, score) in files.iter().take(10) {
        let path = &view.paths[fid];
        let krate = view.crate_of(path).unwrap_or("");
        units.push(Unit {
            kind: "file",
            key: (path.clone(), 0),
            text: format!("{path} {}L {krate}", view.lines(fid))
                .trim_end()
                .to_string(),
            rel: 0.5 * score / ftop,
            covers: covering(path, terms),
            path: path.clone(),
        });
    }

    units
}

fn cost(unit: &Unit) -> usize {
    tokens_of(&unit.text).max(4)
}

fn select(units: Vec<Unit>, terms: &[String], budget: usize) -> Vec<Unit> {
    let mut chosen: Vec<Unit> = Vec::new();
    let mut covered: BTreeSet<String> = BTreeSet::new();
    let mut per_file: HashMap<String, i32> = HashMap::new();
    let mut with_body: HashSet<(String, usize)> = HashSet::new();
    let mut pool = units;
    let mut used = 0;

    loop {
        let mut best: Option<(usize, f64)> = None;

        for (at, unit) in pool.iter().enumerate() {
            let price = cost(unit);

            if used + price > budget || (unit.kind == "ref" && with_body.contains(&unit.key)) {
                continue;
            }

            #[expect(clippy::cast_precision_loss, reason = "term counts are small")]
            let fresh = unit.covers.difference(&covered).count() as f64 / terms.len().max(1) as f64;
            let taken = per_file.get(&unit.path).copied().unwrap_or(0);
            #[expect(clippy::cast_precision_loss, reason = "token counts are small")]
            let ratio =
                unit.rel * (FLOOR + (1.0 - FLOOR) * fresh) * DECAY.powi(taken) / price as f64;

            if ratio > best.map_or(0.0, |b| b.1) {
                best = Some((at, ratio));
            }
        }

        let Some((at, _)) = best else { break };
        let unit = pool.remove(at);

        if unit.kind == "body" {
            with_body.insert(unit.key.clone());
            chosen.retain(|u| !(u.kind == "ref" && u.key == unit.key));
        }

        covered.extend(unit.covers.iter().cloned());
        *per_file.entry(unit.path.clone()).or_insert(0) += 1;
        chosen.push(unit);
        used = chosen.iter().map(cost).sum();
    }

    chosen
}

/// The packed text and the chosen units.
pub fn pack(
    view: &View,
    text: &str,
    budget: usize,
    history: Option<&CoChange>,
) -> (String, Vec<Unit>) {
    let terms = query_terms(text);
    let (files, symbols) = rank(view, text, history, 10);

    if files.is_empty() {
        return ("no matches".to_string(), Vec::new());
    }

    let chosen = select(candidates(view, &files, &symbols, &terms), &terms, budget);
    let mut out = Vec::new();

    for (kind, title) in [
        ("file", "## Files"),
        ("body", "## Code"),
        ("ref", "## References (ctx show NAME or read PATH:A-B)"),
    ] {
        let mut part: Vec<&Unit> = chosen.iter().filter(|u| u.kind == kind).collect();
        part.sort_by(|a, b| b.rel.total_cmp(&a.rel).then_with(|| a.key.cmp(&b.key)));

        if !part.is_empty() {
            out.push(title.to_string());
            out.extend(part.iter().map(|u| u.text.clone()));
        }
    }

    (out.join("\n"), chosen)
}
