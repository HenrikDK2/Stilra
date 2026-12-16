//! The ctx index: per-file facts of the working tree and the inverted postings derived from them.
//!
//! Every call lists the files (`git ls-files -co --exclude-standard`), reuses the cached facts of
//! files whose mtime and size are unchanged (`ctx_cache`), parses the rest in parallel and derives
//! compact postings, so edits and new files are seen immediately and no cache can go stale.

use super::ctx_cache::{self, Stamp, stamp_of};
use super::ctx_parse::{Fact, MAX_ITEMS, facts, indexable};

use super::ctx_shards::Shards;
use super::ctx_terms::split;
use super::ctx_walk::Item;
use crate::common::{Result, process};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub struct Crate {
    pub name: String,
    pub dir: String,
    pub deps: Vec<String>,
}

pub struct View {
    pub root: PathBuf,
    pub paths: Vec<String>,
    pub fid: HashMap<String, usize>,
    pub lens: Vec<f32>,
    pub avg: f64,
    pub slen: f64,
    pub crates: Vec<Crate>,
    post: Shards<(usize, f32)>,
    spost: Shards<(usize, usize, f32)>,
    items: Vec<Vec<Item>>,
    ids: Shards<usize>,
    line_counts: Vec<usize>,
}

fn crate_graph(facts: &[(String, Fact)]) -> Vec<Crate> {
    let found: Vec<Crate> = facts
        .iter()
        .filter(|(path, _)| path.ends_with("Cargo.toml"))
        .filter_map(|(path, fact)| {
            fact.pkg.as_ref().map(|(name, deps)| Crate {
                name: name.clone(),
                dir: path
                    .rsplit_once('/')
                    .map_or(String::new(), |(d, _)| d.to_string()),
                deps: deps.clone(),
            })
        })
        .collect();
    let names: Vec<String> = found.iter().map(|c| c.name.clone()).collect();

    found
        .into_iter()
        .map(|c| Crate {
            // perf-ok: small bounded `names`; linear scan beats building an index
            deps: c.deps.into_iter().filter(|d| names.contains(d)).collect(),
            ..c
        })
        .collect()
}

impl View {
    /// Derive postings from facts sorted by path.
    fn derive(root: PathBuf, facts: Vec<(String, Fact)>) -> View {
        let crates = crate_graph(&facts);
        let mut view = View {
            root,
            paths: Vec::new(),
            fid: HashMap::new(),
            lens: Vec::new(),
            avg: 0.0,
            slen: 0.0,
            crates,
            post: Shards::build(&facts, |fid, fact, put| {
                fact.terms.iter().for_each(|(term, w)| put(term, (fid, *w)));
            }),
            spost: Shards::build(&facts, |fid, fact, put| {
                for (index, terms) in fact.sterms.iter().enumerate() {
                    terms
                        .iter()
                        .for_each(|(term, w)| put(term, (fid, index, *w)));
                }
            }),
            items: Vec::new(),
            ids: Shards::build(&facts, |fid, fact, put| {
                fact.ids.iter().for_each(|ident| put(ident, fid));
            }),
            line_counts: Vec::new(),
        };

        let (mut slen_sum, mut slen_count) = (0.0_f64, 0_usize);
        let mut spent = Vec::new();

        for (fid, (path, fact)) in facts.into_iter().enumerate() {
            view.fid.insert(path.clone(), fid);
            view.paths.push(path);
            view.lens.push(fact.terms.values().sum());
            view.line_counts.push(fact.lines);

            let mut listed = fact.items;
            listed.truncate(MAX_ITEMS);

            for terms in &fact.sterms {
                slen_sum += terms.values().map(|w| f64::from(*w)).sum::<f64>();
                slen_count += 1;
            }

            view.items.push(listed);
            spent.push((fact.terms, fact.sterms, fact.ids));
        }

        // Freeing the term tables takes as long as deriving from them: not on the critical path.
        std::thread::spawn(move || drop(spent));

        let total: f64 = view.lens.iter().map(|l| f64::from(*l)).sum();
        view.avg = total / view.lens.len().max(1) as f64;
        view.slen = slen_sum / slen_count.max(1) as f64;

        view
    }

    pub fn postings(&self, term: &str) -> &[(usize, f32)] {
        self.post.get(term)
    }

    pub fn spostings(&self, term: &str) -> &[(usize, usize, f32)] {
        self.spost.get(term)
    }

    pub fn items(&self, fid: usize) -> &[Item] {
        &self.items[fid]
    }

    /// File ids whose text names `ident` exactly.
    pub fn referencing(&self, ident: &str) -> &[usize] {
        self.ids.get(ident)
    }

    pub fn lines(&self, fid: usize) -> usize {
        self.line_counts[fid]
    }

    pub fn text_of(&self, path: &str) -> String {
        std::fs::read(self.root.join(path))
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default()
    }

    pub fn crate_of(&self, path: &str) -> Option<&str> {
        let mut best: Option<&Crate> = None;

        for krate in &self.crates {
            let inside = krate.dir.is_empty()
                || path
                    .strip_prefix(krate.dir.as_str())
                    .is_some_and(|r| r.starts_with('/'));

            if inside && best.is_none_or(|b| krate.dir.len() > b.dir.len()) {
                best = Some(krate);
            }
        }

        best.map(|c| c.name.as_str())
    }

    pub fn crate_named(&self, name: &str) -> Option<&Crate> {
        self.crates.iter().find(|c| c.name == name)
    }

    /// `(fid, index)` of items named NAME (`Type::name` and `path:name` narrow it).
    pub fn find_symbol(&self, name: &str) -> Vec<(usize, usize)> {
        let (path, rest) = match name.rsplit_once(':') {
            Some((path, rest)) if !name.contains("::") => (path, rest),
            _ => ("", name),
        };

        let (parent, leaf) = rest.rsplit_once("::").unwrap_or(("", rest));
        let words = split(leaf);

        let mut candidates: Vec<(usize, usize)> = match words.first() {
            Some(word) => self
                .spostings(word)
                .iter()
                .map(|&(f, i, _)| (f, i))
                .collect(),
            None => (0..self.paths.len())
                .flat_map(|f| (0..self.items[f].len()).map(move |i| (f, i)))
                .collect(),
        };

        candidates.sort_unstable();
        candidates.dedup();
        candidates.retain(|&(fid, index)| {
            let item = &self.items[fid][index];

            item.name == leaf
                && (parent.is_empty() || item.parent == parent)
                && (path.is_empty() || self.paths[fid].ends_with(path))
        });

        candidates
    }
}

fn listed(root: &Path) -> Result<Vec<String>> {
    let out = process::capture(
        "git",
        &[
            "-C",
            &root.display().to_string(),
            "ls-files",
            "-z",
            "-co",
            "--exclude-standard",
        ],
    )?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut paths: Vec<String> = text
        .split('\0')
        .filter(|p| !p.is_empty() && indexable(p))
        .map(str::to_string)
        .collect();
    paths.sort_unstable();
    paths.dedup();

    Ok(paths)
}

type Entry = (String, Stamp, Fact);

/// Parse the files in parallel; the stamp is read before the file so a racing edit re-parses.
fn parse_all(root: &Path, paths: &[String]) -> Vec<Entry> {
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(8);
    let size = paths.len().div_ceil(workers).max(1);

    std::thread::scope(|scope| {
        #[expect(
            clippy::needless_collect,
            reason = "perf-ok: every thread starts before the first join"
        )]
        let handles: Vec<_> = paths
            .chunks(size)
            .map(|chunk| {
                scope.spawn(move || {
                    chunk
                        .iter()
                        .filter_map(|path| {
                            let stamp = stamp_of(&root.join(path))?;
                            let bytes = std::fs::read(root.join(path)).ok()?;
                            let text = String::from_utf8_lossy(&bytes);

                            Some((path.clone(), stamp, facts(path, &text)))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();

        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    })
}

/// Build the index of ROOT's working tree; the second value is the number of parsed files.
pub fn ensure(root: &Path) -> Result<(View, usize)> {
    let paths = listed(root)?;
    let mut cached = ctx_cache::load(root);
    let (mut entries, mut missing) = (Vec::<Entry>::new(), Vec::<String>::new());

    for path in paths {
        match (stamp_of(&root.join(&path)), cached.remove(&path)) {
            (Some(now), Some((then, fact))) if now == then => entries.push((path, now, fact)),
            _ => missing.push(path),
        }
    }

    let count = missing.len();
    let fresh = parse_all(root, &missing);
    entries.extend(fresh);
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    if count > 0 || !cached.is_empty() {
        let refs: Vec<_> = entries.iter().map(|(p, s, f)| (p.clone(), *s, f)).collect();

        ctx_cache::store(root, &refs);
    }

    let parsed = entries
        .into_iter()
        .map(|(path, _, fact)| (path, fact))
        .collect();

    Ok((View::derive(root.to_path_buf(), parsed), count))
}

/// Term count of the symbol postings, for `ctx index`.
pub fn symbol_term_count(view: &View) -> usize {
    view.spost.len()
}
