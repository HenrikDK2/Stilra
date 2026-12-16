//! Git co-change statistics for ctx ranking: which files change together, and how recently.
//!
//! `CoChange::add` folds one commit in; commits touching more than `WIDE` indexable files
//! (sweeping renames, formatting) are counted for churn but not paired. `ensure` keeps a cache
//! keyed by HEAD under `.target/ctx/cochange.tsv` and extends it with `old..HEAD` when HEAD moved
//! forward; any other move rebuilds it.

use super::ctx_parse::indexable;
use crate::common::Result;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

const WIDE: usize = 30;
const WINDOW: usize = 200;
const FORMAT: &str = "ctx-cochange 1";

#[derive(Default)]
pub struct CoChange {
    count: HashMap<String, u32>,
    pairs: HashMap<String, HashMap<String, u32>>,
    window: VecDeque<Vec<String>>,
    head: Option<String>,
}

impl CoChange {
    pub fn add(&mut self, files: &[String]) {
        let files: Vec<String> = files
            .iter()
            .filter(|f| indexable(f))
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        if self.window.len() == WINDOW {
            self.window.pop_front();
        }

        for path in &files {
            *self.count.entry(path.clone()).or_insert(0) += 1;
        }

        if files.len() <= WIDE {
            for path in &files {
                let row = self.pairs.entry(path.clone()).or_default();

                for other in files.iter().filter(|o| *o != path) {
                    *row.entry(other.clone()).or_insert(0) += 1;
                }
            }
        }

        self.window.push_back(files);
    }

    /// Changes within the recent window, by path.
    pub fn recent(&self) -> HashMap<String, u32> {
        let mut counts = HashMap::new();

        for path in self.window.iter().flatten() {
            *counts.entry(path.clone()).or_insert(0) += 1;
        }

        counts
    }

    /// `(other, confidence)` with confidence = together / changes of `path`, best first.
    pub fn neighbours(&self, path: &str, limit: usize) -> Vec<(String, f64)> {
        let Some(row) = self.pairs.get(path) else {
            return Vec::new();
        };

        let total = f64::from(self.count.get(path).copied().unwrap_or(1).max(1));
        let mut ranked: Vec<(&String, &u32)> = row.iter().collect();
        ranked.sort_unstable_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));

        ranked
            .into_iter()
            .take(limit)
            .map(|(other, together)| (other.clone(), f64::from(*together) / total))
            .collect()
    }

    fn dump(&self) -> String {
        let mut out = format!(
            "{FORMAT}\nhead\t{}\n",
            self.head.clone().unwrap_or_default()
        );
        let mut counts: Vec<_> = self.count.iter().collect();
        counts.sort_unstable();

        for (path, n) in counts {
            let _ = writeln!(out, "c\t{path}\t{n}");
        }

        let mut rows: Vec<_> = self.pairs.iter().collect();
        rows.sort_by_key(|(path, _)| *path);

        for (path, row) in rows {
            let mut cells: Vec<_> = row.iter().collect();
            cells.sort_unstable();

            for (other, n) in cells {
                let _ = writeln!(out, "p\t{path}\t{other}\t{n}");
            }
        }

        for files in &self.window {
            let _ = writeln!(out, "w\t{}", files.join("\t"));
        }

        out
    }

    fn load(text: &str) -> Option<CoChange> {
        let mut lines = text.lines();
        let mut found = CoChange::default();

        if lines.next()? != FORMAT {
            return None;
        }

        for line in lines {
            let cells: Vec<&str> = line.split('\t').collect();

            match cells.as_slice() {
                ["head", head] if !head.is_empty() => found.head = Some((*head).to_string()),
                ["c", path, n] => {
                    found.count.insert((*path).to_string(), n.parse().ok()?);
                }
                ["p", path, other, n] => {
                    found
                        .pairs
                        .entry((*path).to_string())
                        .or_default()
                        .insert((*other).to_string(), n.parse().ok()?);
                }
                ["w", files @ ..] => found.window.push_back(
                    files
                        .iter()
                        .filter(|f| !f.is_empty())
                        .map(|f| (*f).to_string())
                        .collect(),
                ),
                _ => {}
            }
        }

        Some(found)
    }
}

fn git(root: &Path, args: &[&str]) -> String {
    Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default()
}

/// Files of the non-merge commits in `range`, oldest first.
fn commits(root: &Path, range: &str) -> Vec<Vec<String>> {
    let out = git(
        root,
        &[
            "log",
            "--no-merges",
            "--no-renames",
            "--format=%x01",
            "--name-only",
            range,
        ],
    );
    let mut found: Vec<Vec<String>> = out
        .split('\x01')
        .skip(1)
        .map(|block| {
            block
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(str::to_string)
                .collect()
        })
        .collect();
    found.reverse();

    found
}

/// The co-change table for HEAD, cached under `.target/ctx`.
pub fn ensure(root: &Path) -> Result<CoChange> {
    let path = root.join(".target/ctx/cochange.tsv");
    let head = git(root, &["rev-parse", "HEAD"]).trim().to_string();
    let mut history = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| CoChange::load(&text))
        .unwrap_or_default();

    if history.head.as_deref() == Some(head.as_str()) {
        return Ok(history);
    }

    let ancestor = history.head.as_ref().is_some_and(|old| {
        Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["merge-base", "--is-ancestor", old, &head])
            .output()
            .is_ok_and(|out| out.status.success())
    });

    let added = if ancestor {
        let old = history.head.clone().unwrap_or_default();
        commits(root, &format!("{old}..{head}"))
    } else {
        history = CoChange::default();
        commits(root, &head)
    };

    for files in &added {
        history.add(files);
    }

    history.head = Some(head);

    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
        let temporary = path.with_extension(format!("tmp{}", std::process::id()));

        if std::fs::write(&temporary, history.dump()).is_ok() {
            let _ = std::fs::rename(&temporary, &path);
        }
    }

    Ok(history)
}
