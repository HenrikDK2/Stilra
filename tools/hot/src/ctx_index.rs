//! The ctx index: per-file facts of the working tree and the inverted postings derived from them.
//!
//! Every call lists the files (`git ls-files -co --exclude-standard`), reuses the cached facts of
//! files whose mtime and size are unchanged (`ctx_cache`), parses the rest in parallel and derives
//! compact postings, so edits and new files are seen immediately and no cache can go stale.

use super::ctx_cache::{self, Stamp, stamp_of};
use super::ctx_parse::{Fact, MAX_ITEMS};

use super::ctx_disk::{Codec, DiskMap};
use super::ctx_scan::{Entry, listed, parse_all, stamped_dirs};
use super::ctx_shards::Shards;
use super::ctx_snap::{self, ItemsAt};
use super::ctx_terms::split;
use super::ctx_walk::Item;
use crate::common::Result;
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub struct Crate {
    pub name: String,
    pub dir: String,
    pub deps: Vec<String>,
}

/// Posting lists held in memory (just built) or read on demand from the snapshot.
pub enum Postings<V> {
    Mem(Shards<V>),
    Disk(DiskMap),
}

impl<V: Codec + Send> Postings<V> {
    pub fn get(&self, key: &str) -> Cow<'_, [V]> {
        match self {
            Self::Mem(shards) => Cow::Borrowed(Shards::get(shards, key)),
            Self::Disk(map) => map.get(key),
        }
    }

    pub fn iter(&self) -> Box<dyn Iterator<Item = (&String, &Vec<V>)> + '_> {
        match self {
            Self::Mem(shards) => Box::new(shards.iter()),
            Self::Disk(_) => Box::new(std::iter::empty()),
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::Mem(shards) => shards.len(),
            Self::Disk(map) => map.count,
        }
    }
}

pub struct View {
    pub root: PathBuf,
    pub paths: Vec<String>,
    pub fid: HashMap<String, usize>,
    pub lens: Vec<f32>,
    pub avg: f64,
    pub slen: f64,
    pub crates: Vec<Crate>,
    pub post: Postings<(usize, f32)>,
    pub spost: Postings<(usize, usize, f32)>,
    items: Vec<OnceLock<Vec<Item>>>,
    items_at: Option<ItemsAt>,
    pub ids: Postings<usize>,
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
            post: Postings::Mem(Shards::build(&facts, |fid, fact, put| {
                fact.terms.iter().for_each(|(term, w)| put(term, (fid, *w)));
            })),
            spost: Postings::Mem(Shards::build(&facts, |fid, fact, put| {
                for (index, terms) in fact.sterms.iter().enumerate() {
                    terms
                        .iter()
                        .for_each(|(term, w)| put(term, (fid, index, *w)));
                }
            })),
            items: Vec::new(),
            items_at: None,
            ids: Postings::Mem(Shards::build(&facts, |fid, fact, put| {
                fact.ids.iter().for_each(|ident| put(ident, fid));
            })),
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

            view.items.push(OnceLock::from(listed));
            spent.push((fact.terms, fact.sterms, fact.ids));
        }

        // Freeing the term tables takes as long as deriving from them: not on the critical path.
        std::thread::spawn(move || drop(spent));

        let total: f64 = view.lens.iter().map(|l| f64::from(*l)).sum();
        view.avg = total / view.lens.len().max(1) as f64;
        view.slen = slen_sum / slen_count.max(1) as f64;

        view
    }

    /// A view answered from the snapshot: lists and items are read when a query asks.
    #[expect(
        clippy::too_many_arguments,
        reason = "one constructor for the snapshot reader"
    )]
    pub fn from_disk(
        root: &Path,
        paths: Vec<String>,
        lens: Vec<f32>,
        line_counts: Vec<usize>,
        (avg, slen): (f64, f64),
        crates: Vec<Crate>,
        [post, spost, ids]: [DiskMap; 3],
        items_at: ItemsAt,
    ) -> View {
        View {
            root: root.to_path_buf(),
            fid: paths
                .iter()
                .cloned()
                .enumerate()
                .map(|(i, p)| (p, i))
                .collect(),
            items: paths.iter().map(|_| OnceLock::new()).collect(),
            paths,
            lens,
            avg,
            slen,
            crates,
            post: Postings::Disk(post),
            spost: Postings::Disk(spost),
            ids: Postings::Disk(ids),
            items_at: Some(items_at),
            line_counts,
        }
    }

    pub fn postings(&self, term: &str) -> Cow<'_, [(usize, f32)]> {
        self.post.get(term)
    }

    pub fn spostings(&self, term: &str) -> Cow<'_, [(usize, usize, f32)]> {
        self.spost.get(term)
    }

    pub fn items(&self, fid: usize) -> &[Item] {
        self.items[fid].get_or_init(|| {
            self.items_at
                .as_ref()
                .map_or_else(Vec::new, |at| at.load(fid))
        })
    }

    /// File ids whose text names `ident` exactly.
    pub fn referencing(&self, ident: &str) -> Cow<'_, [usize]> {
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
                .flat_map(|f| (0..self.items(f).len()).map(move |i| (f, i)))
                .collect(),
        };

        candidates.sort_unstable();
        candidates.dedup();
        candidates.retain(|&(fid, index)| {
            let item = &self.items(fid)[index];

            item.name == leaf
                && (parent.is_empty() || item.parent == parent)
                && (path.is_empty() || self.paths[fid].ends_with(path))
        });

        candidates
    }
}

/// Build the index of ROOT's working tree; the second value is the number of parsed files.
pub fn ensure(root: &Path) -> Result<(View, usize)> {
    if let Some(view) = ctx_snap::open(root) {
        return Ok((view, 0));
    }

    let paths = listed(root)?;
    let dirs = stamped_dirs(root, &paths);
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

    let stamps: Vec<Stamp> = entries.iter().map(|(_, stamp, _)| *stamp).collect();
    let parsed = entries
        .into_iter()
        .map(|(path, _, fact)| (path, fact))
        .collect();
    let view = View::derive(root.to_path_buf(), parsed);
    let _ = ctx_snap::write(root, &view, &stamps, &dirs);

    Ok((view, count))
}

/// Term count of the symbol postings, for `ctx index`.
pub fn symbol_term_count(view: &View) -> usize {
    view.spost.len()
}
