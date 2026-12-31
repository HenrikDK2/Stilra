use std::{fmt::Write, fs, path::PathBuf};

use super::ArchiveFormat;

const MEASURE_LIMIT: usize = 5000;

/// Picks `name.ext`, else the first `name (N).ext` not reported as taken.
pub fn free_name_among(name: &str, format: ArchiveFormat, taken: impl Fn(&str) -> bool) -> String {
    let suffix = format.suffix();
    let mut candidate = format!("{name}.{suffix}");
    if !taken(&candidate) {
        return candidate;
    }

    for number in 2..=u32::MAX {
        candidate.clear();
        if write!(&mut candidate, "{name} ({number}).{suffix}").is_err() {
            return String::new();
        }
        if !taken(&candidate) {
            return candidate;
        }
    }

    String::new()
}

/// Total size of regular files, or `None` when the tree is too large to measure inline.
/// Intended to run on a worker thread, never on the UI thread.
pub fn measure_sources(sources: &[PathBuf]) -> Option<u64> {
    let mut waiting = sources.to_vec();
    let (mut total, mut seen) = (0u64, 0usize);

    while let Some(path) = waiting.pop() {
        seen += 1;

        if seen > MEASURE_LIMIT {
            return None;
        }

        let metadata = path.symlink_metadata().ok()?;

        if metadata.is_dir() {
            for child in fs::read_dir(&path).ok()? {
                if seen + waiting.len() >= MEASURE_LIMIT {
                    return None;
                }
                waiting.push(child.ok()?.path());
            }
        } else if metadata.is_file() {
            total = total.saturating_add(metadata.len());
        }
    }

    Some(total)
}
