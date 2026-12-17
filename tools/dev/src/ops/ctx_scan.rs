//! Listing and parsing the indexable files of the working tree for the ctx index.

use super::ctx_cache::{Stamp, stamp_of};
use super::ctx_parse::{Fact, facts, indexable};
use crate::common::{Result, process};
use std::path::Path;

pub fn listed(root: &Path) -> Result<Vec<String>> {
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

pub type Entry = (String, Stamp, Fact);

/// Parse the files in parallel; the stamp is read before the file so a racing edit re-parses.
pub fn parse_all(root: &Path, paths: &[String]) -> Vec<Entry> {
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

/// The stamps of every directory holding an indexed file, taken before the files are read: a file
/// added or removed later moves its directory's stamp and invalidates the snapshot.
pub fn stamped_dirs(root: &Path, paths: &[String]) -> Vec<(String, Stamp)> {
    let mut dirs: Vec<&str> = paths
        .iter()
        .map(|p| p.rsplit_once('/').map_or(".", |(d, _)| d))
        .collect();
    dirs.sort_unstable();
    dirs.dedup();

    dirs.into_iter()
        .filter_map(|d| Some((d.to_string(), stamp_of(&root.join(d))?)))
        .collect()
}
