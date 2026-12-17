//! `--analyze DIR...`: several finished batches of the same switches pooled into one analysis.

use super::batch::{Batch, hits_merge, load};
use super::hits;
use crate::common::Result;
use std::path::{Path, PathBuf};

fn tag(dir: &Path) -> String {
    dir.file_name().map_or_else(
        || dir.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Load `dirs` and pool them: runs and counters add up, ABBA block numbers are shifted so blocks
/// of different batches stay apart, and run labels name their directory. One directory is read
/// as it is.
pub fn load_many(dirs: &[PathBuf], metric: Option<&str>) -> Result<Batch> {
    let (first, rest) = dirs.split_first().ok_or("no batch directory")?;
    let mut pooled = load(first, metric)?;
    if rest.is_empty() {
        return Ok(pooled);
    }
    relabel(&mut pooled, &tag(first));
    for dir in rest {
        let mut next = load(dir, Some(&pooled.metric))?;
        if next.names != pooled.names {
            return Err(format!(
                "{} screens {:?}, not {:?}: only batches of the same switches pool",
                dir.display(),
                next.names,
                pooled.names
            ));
        }
        relabel(&mut next, &tag(dir));
        let shift = 1 + pooled
            .runs
            .iter()
            .filter_map(|r| r.pair.map(|(_, block)| block))
            .max()
            .unwrap_or(0);
        for run in &mut next.runs {
            run.pair = run.pair.map(|(s, block)| (s, block + shift));
        }
        if next.kind != pooled.kind {
            pooled.kind = "pooled".into();
        }
        pooled.planned += next.planned;
        pooled.runs.extend(next.runs);
        pooled.failed.extend(next.failed);
        pooled.uncounted.extend(next.uncounted);
        pooled.times.extend(next.times);
        pooled.counters |= next.counters;
        hits::merge(&mut pooled.tallies, next.tallies);
        hits_merge(&mut pooled.hits, next.hits);
    }
    pooled.folded = None;
    pooled.budget = None;
    Ok(pooled)
}

fn relabel(batch: &mut Batch, tag: &str) {
    for (label, _) in &mut batch.times {
        *label = format!("{tag}/{label}");
    }
    for (label, _) in &mut batch.uncounted {
        *label = format!("{tag}/{label}");
    }
}
