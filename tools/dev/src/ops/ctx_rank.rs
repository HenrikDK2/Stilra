//! Deterministic hybrid ranking for ctx: BM25F over fielded terms, then structural reranks.
//!
//! file score = BM25(path, symbol names, docs, body)                         (lexical)
//!            + SYMBOL x best symbol BM25 in the file                         (structure)
//!            + COCHANGE x sum over top seeds of seed score x P(file | seed)  (git history)
//!            + CHURN x log(1 + recent changes)                               (git history)
//! symbol score = BM25(name, parent, doc) + SPAN x BM25 in its lines + FILE x file score
//!
//! No inference: every number is a count from the index or git, so equal inputs give equal output.

use super::ctx_history::CoChange;
use super::ctx_index::View;
use super::ctx_terms::{query_terms, split};
use std::collections::HashMap;
use std::hash::Hash;

const K1: f64 = 1.2;
const B: f64 = 0.75;
const SYMBOL: f64 = 0.25;
const COCHANGE: f64 = 0.3;
const SEEDS: usize = 5;
const CHURN: f64 = 0.8;
const FILE: f64 = 3.0;
const SPAN_FILES: usize = 5;
pub const CONTAINERS: &[&str] = &["impl", "mod", "trait", "class"];

pub type Files = Vec<(usize, f64)>;
pub type Symbols = Vec<(usize, usize, f64)>;

fn idf(total: f64, hits: usize) -> f64 {
    #[expect(clippy::cast_precision_loss, reason = "posting counts are small")]
    let hits = hits as f64;

    (1.0 + (total - hits + 0.5) / (hits + 0.5)).ln()
}

/// `{key: score}` for `[(term, [(key, weight)])]` with per-key length `lens(key)`.
fn bm25<K: Hash + Eq + Copy>(
    postings: &[impl AsRef<[(K, f32)]>],
    total: f64,
    lens: &dyn Fn(K) -> f64,
    avg: f64,
    slope: f64,
) -> HashMap<K, f64> {
    let mut scores = HashMap::new();

    for plist in postings.iter().map(AsRef::as_ref).filter(|p| !p.is_empty()) {
        let weight_idf = idf(total, plist.len());

        for &(key, weight) in plist {
            let weight = f64::from(weight);
            let norm = weight / (weight + K1 * (1.0 - slope + slope * lens(key) / avg));
            *scores.entry(key).or_insert(0.0) += weight_idf * norm * (K1 + 1.0);
        }
    }

    scores
}

fn sorted_files(view: &View, scores: &HashMap<usize, f64>) -> Files {
    let mut files: Files = scores.iter().map(|(&f, &s)| (f, s)).collect();
    files.sort_unstable_by(|a, b| {
        b.1.total_cmp(&a.1)
            .then_with(|| view.paths[a.0].cmp(&view.paths[b.0]))
    });

    files
}

fn rerank(view: &View, scores: &mut HashMap<usize, f64>, history: &CoChange) {
    let mut seeds: Vec<(usize, f64)> = scores.iter().map(|(&f, &s)| (f, s)).collect();
    seeds.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    seeds.truncate(SEEDS);
    let top = seeds.first().map_or(1.0, |s| s.1);
    let mut bonus: HashMap<usize, f64> = HashMap::new();

    for &(fid, score) in &seeds {
        for (other, confidence) in history.neighbours(&view.paths[fid], 40) {
            if let Some(&ofid) = view.fid.get(&other) {
                *bonus.entry(ofid).or_insert(0.0) += COCHANGE * (score / top) * confidence * top;
            }
        }
    }

    for (fid, extra) in bonus {
        *scores.entry(fid).or_insert(0.0) += extra;
    }

    let recent = history.recent();

    for (fid, score) in scores.iter_mut() {
        let count = f64::from(recent.get(&view.paths[*fid]).copied().unwrap_or(0));
        *score += CHURN * count.ln_1p() * (top / 10.0);
    }
}

/// BM25 of the query terms inside each item's own line span, for the given files.
fn span_scores(
    view: &View,
    fids: &[usize],
    idfs: &[(String, f64)],
) -> HashMap<(usize, usize), f64> {
    let mut found = HashMap::new();

    for &fid in fids {
        let items = view.items(fid);

        if items.is_empty() {
            continue;
        }

        let text = view.text_of(&view.paths[fid]);
        let mut cumulative: Vec<Vec<usize>> = vec![vec![0]; idfs.len()];

        for line in text.lines() {
            let words = split(line);

            for ((term, _), running) in idfs.iter().zip(&mut cumulative) {
                let count = words.iter().filter(|w| *w == term).count();
                running.push(running[running.len() - 1] + count);
            }
        }

        let size = cumulative.first().map_or(0, |r| r.len() - 1);
        let leaves: Vec<(usize, &super::ctx_walk::Item)> = items
            .iter()
            .enumerate()
            .filter(|(_, it)| !CONTAINERS.contains(&it.kind.as_str()) && it.start <= size)
            .collect();
        #[expect(clippy::cast_precision_loss, reason = "line counts are small")]
        let avg = leaves
            .iter()
            .map(|(_, it)| (it.end - it.start + 1) as f64)
            .sum::<f64>()
            / leaves.len().max(1) as f64;

        for (index, item) in leaves {
            let (start, end) = (item.start - 1, item.end.min(size));
            #[expect(clippy::cast_precision_loss, reason = "line counts are small")]
            let length = end.saturating_sub(start) as f64;
            let mut total = 0.0;

            for ((_, weight), running) in idfs.iter().zip(&cumulative) {
                #[expect(clippy::cast_precision_loss, reason = "counts are small")]
                let count = (running[end] - running[start]) as f64;

                if count > 0.0 {
                    total += weight * count * (K1 + 1.0)
                        / (count + K1 * (1.0 - 0.75 + 0.75 * length / avg));
                }
            }

            if total > 0.0 {
                found.insert((fid, index), total);
            }
        }
    }

    found
}

/// Ranked files and symbols for the query text, best first.
pub fn rank(view: &View, text: &str, history: Option<&CoChange>, limit: usize) -> (Files, Symbols) {
    let terms = query_terms(text);

    if terms.is_empty() {
        return (Vec::new(), Vec::new());
    }

    #[expect(clippy::cast_precision_loss, reason = "file counts are small")]
    let total = view.paths.len() as f64;
    let owned: Vec<_> = terms.iter().map(|t| view.postings(t)).collect();
    let file_post: Vec<&[(usize, f32)]> = owned.iter().map(|c| &**c).collect();
    let mut scores = bm25(&file_post, total, &|f| f64::from(view.lens[f]), view.avg, B);
    let sym_post: Vec<Vec<((usize, usize), f32)>> = terms
        .iter()
        .map(|t| {
            view.spostings(t)
                .iter()
                .map(|&(f, i, w)| ((f, i), w))
                .collect()
        })
        .collect();
    let mut slens: HashMap<(usize, usize), f64> = HashMap::new();

    for &(key, weight) in sym_post.iter().flatten() {
        *slens.entry(key).or_insert(0.0) += f64::from(weight);
    }

    #[expect(clippy::cast_precision_loss, reason = "symbol counts are small")]
    let sym_total = slens.len().max(1) as f64 * 4.0;
    let sym = bm25(
        &sym_post,
        sym_total,
        &|k| slens[&k].max(3.0),
        view.slen,
        0.3,
    );
    let mut best_sym: HashMap<usize, f64> = HashMap::new();

    for (&(fid, _), &score) in &sym {
        let slot = best_sym.entry(fid).or_insert(0.0);
        *slot = slot.max(score);
    }

    for (fid, score) in best_sym {
        *scores.entry(fid).or_insert(0.0) += SYMBOL * score;
    }

    if let Some(history) = history {
        rerank(view, &mut scores, history);
    }

    let files = sorted_files(view, &scores);
    let top = files.first().map_or(1.0, |f| f.1);
    let norm: HashMap<usize, f64> = files
        .iter()
        .take(limit * 5)
        .map(|&(f, s)| (f, s / top))
        .collect();
    let idfs: Vec<(String, f64)> = terms
        .iter()
        .zip(&file_post)
        .filter(|(_, p)| !p.is_empty())
        .map(|(t, p)| (t.clone(), idf(total, p.len())))
        .collect();
    let span_fids: Vec<usize> = files.iter().take(SPAN_FILES).map(|f| f.0).collect();
    let spans = span_scores(view, &span_fids, &idfs);
    let mut keys: Vec<(usize, usize)> = sym.keys().chain(spans.keys()).copied().collect();
    keys.sort_unstable();
    keys.dedup();
    let mut symbols: Symbols = keys
        .into_iter()
        .filter(|&(f, i)| !CONTAINERS.contains(&view.items(f)[i].kind.as_str()))
        .map(|(f, i)| {
            let score = sym.get(&(f, i)).copied().unwrap_or(0.0)
                + spans.get(&(f, i)).copied().unwrap_or(0.0)
                + FILE * norm.get(&f).copied().unwrap_or(0.0);

            (f, i, score)
        })
        .collect();
    symbols.sort_unstable_by(|a, b| {
        b.2.total_cmp(&a.2)
            .then_with(|| view.paths[a.0].cmp(&view.paths[b.0]))
            .then(a.1.cmp(&b.1))
    });

    (files, symbols)
}
