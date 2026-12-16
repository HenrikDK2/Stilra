//! Per-file memory of the perf check: contents that produced no finding under this tool binary are
//! skipped on the next run, so one edited file costs one scan. `STILRA_CHECK_CACHE=0` bypasses it.

use crate::memo;
use std::collections::HashSet;
use std::hash::Hasher;
use std::path::PathBuf;

pub struct Clean {
    file: PathBuf,
    known: HashSet<u128>,
}

/// Identity of a source text: its length and two independent 64-bit hashes.
pub fn digest(text: &[u8]) -> u128 {
    let mut parts = [0u64; 2];
    for (seed, part) in parts.iter_mut().enumerate() {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        hasher.write_usize(seed + text.len());
        hasher.write(text);
        *part = hasher.finish();
    }
    (u128::from(parts[0]) << 64) | u128::from(parts[1])
}

impl Clean {
    /// The remembered clean contents, or None when caching is off or not computable.
    pub fn open() -> Option<Self> {
        if std::env::var("STILRA_CHECK_CACHE").is_ok_and(|v| v == "0") {
            return None;
        }
        let directory = memo::directory()?;
        let key = memo::exe_digest(&directory)?;
        let file = directory.join(format!("perf-files-{}", &key[..32]));
        let known = std::fs::read(&file)
            .ok()
            .map(|bytes| {
                bytes
                    .as_chunks::<16>()
                    .0
                    .iter()
                    .map(|c| u128::from_le_bytes(*c))
                    .collect()
            })
            .unwrap_or_default();
        Some(Self { file, known })
    }

    pub fn knows(&self, digest: u128) -> bool {
        self.known.contains(&digest)
    }

    /// Replaces the memory with `clean` (the contents that passed in this run).
    pub fn save(&self, clean: &HashSet<u128>) {
        if *clean == self.known {
            return;
        }
        let Some(directory) = self.file.parent() else {
            return;
        };
        let _ = std::fs::create_dir_all(directory);
        if let Ok(listing) = std::fs::read_dir(directory) {
            for old in listing.flatten().filter(|e| {
                let name = e.file_name();
                name.to_string_lossy().starts_with("perf-files-") && e.path() != self.file
            }) {
                let _ = std::fs::remove_file(old.path());
            }
        }
        let bytes: Vec<u8> = clean.iter().flat_map(|d| d.to_le_bytes()).collect();
        let partial = self.file.with_extension("partial");
        if std::fs::write(&partial, bytes).is_ok() {
            let _ = std::fs::rename(&partial, &self.file);
        }
    }
}
