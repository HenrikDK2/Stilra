//! Size of the Stilra cache directory, so the report can show its growth over a capture.

use std::path::{Path, PathBuf};

/// Periodic recorder samples leave the gauge null. Standalone samples
/// and both boundaries retain the full measurement.
#[derive(Clone, Copy)]
pub enum Sample {
    Boundary,
    Interval,
}

impl Sample {
    pub fn bytes(self, read: impl FnOnce() -> Option<u64>) -> Option<u64> {
        match self {
            Self::Boundary => read(),
            Self::Interval => None,
        }
    }
}

/// Entries visited at most per sample; a larger tree reads as unavailable, never as partial.
const LIMIT: usize = 50_000;

/// Total file bytes under `root` without following links; `None` when missing or over `LIMIT`.
pub fn dir_bytes(root: &Path) -> Option<u64> {
    std::fs::symlink_metadata(root)
        .ok()?
        .is_dir()
        .then_some(())?;
    let (mut pending, mut total, mut visited) = (vec![root.to_path_buf()], 0_u64, 0_usize);

    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).ok()? {
            visited += 1;

            if visited > LIMIT {
                return None;
            }

            let entry = entry.ok()?;
            let metadata = std::fs::symlink_metadata(entry.path()).ok()?;
            if metadata.is_dir() {
                pending.push(entry.path());
            } else if metadata.is_file() {
                total = total.checked_add(metadata.len())?;
            }
        }
    }

    Some(total)
}

/// `$XDG_CACHE_HOME/stilra`, else `$HOME/.cache/stilra`.
pub fn stilra_cache() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".cache")))?;

    Some(base.join("stilra"))
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )]

    use super::*;

    #[test]
    fn sums_nested_files_and_ignores_links_and_missing_roots() {
        let root = std::env::temp_dir().join(format!("stilra-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::write(root.join("one"), [0_u8; 10]).unwrap();
        std::fs::write(root.join("a/b/two"), [0_u8; 25]).unwrap();
        std::os::unix::fs::symlink(root.join("one"), root.join("a/link")).unwrap();
        assert_eq!(dir_bytes(&root), Some(35));
        let mut walks = 0;
        for kind in [
            Sample::Boundary,
            Sample::Interval,
            Sample::Interval,
            Sample::Boundary,
        ] {
            kind.bytes(|| {
                walks += 1;
                dir_bytes(&root)
            });
        }

        assert_eq!(walks, 2);
        assert_eq!(dir_bytes(&root.join("missing")), None);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
