//! Establish private runtime ownership before opening session control or state files.

use crate::common::Result;
use std::fs;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};

pub fn prepare(path: &Path) -> Result<PathBuf> {
    let error = |error| format!("session runtime {}: {error}", path.display());
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(error)?;
    let root = fs::canonicalize(path).map_err(error)?;
    let uid = fs::metadata("/proc/self")
        .map_err(|error| {
            format!(
                "session runtime {}: current user unavailable: {error}",
                root.display()
            )
        })?
        .uid();
    validate(&root, uid)?;
    Ok(root)
}

fn validate(root: &Path, uid: u32) -> Result<()> {
    let metadata = fs::metadata(root)
        .map_err(|error| format!("session runtime {}: {error}", root.display()))?;

    if !metadata.is_dir() || metadata.uid() != uid {
        return Err(format!(
            "session runtime {} must be a directory owned by uid {uid} (owner uid {})",
            root.display(),
            metadata.uid()
        ));
    }

    let mode = metadata.mode() & 0o777;

    if mode != 0o700 {
        return Err(format!(
            "session runtime {} has mode {mode:04o}; expected 0700",
            root.display()
        ));
    }

    Ok(())
}

#[cfg(test)]
#[path = "../tests/session_runtime/ownership.rs"]
mod tests;
