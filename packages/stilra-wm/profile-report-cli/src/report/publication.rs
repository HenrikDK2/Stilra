//! Serialize reruns and retain the prior generation until the final report commits.
//! Products are replaced by rename, so hard links retain old inodes without copying traces.
use std::{fs, io, path::Path};
use stilra_os_files::file_tree::Stage;

const PRODUCTS: &[&str] = &[
    "capture.json",
    "trace.json",
    "memory-diagnostics.json",
    "memory-diagnostics.md",
    "gpu.evidence.json",
    "stacks.evidence.json",
    "stacks.md",
    "frames.evidence.json",
    "services.evidence.json",
    "collector.evidence.json",
    "report.md",
    "report.txt",
    "scores.json",
    "report.json",
];

pub(super) fn rebuild<T>(directory: &Path, run: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    let lock = fs::File::open(directory)?;
    lock.lock()?;
    let previous = Stage::with_prefix(directory, ".report-")?;
    for name in PRODUCTS {
        let path = directory.join(name);
        match path.symlink_metadata() {
            Ok(metadata) if metadata.is_file() => fs::hard_link(path, previous.path().join(name))?,
            Ok(_) => {
                return Err(io::Error::other(format!(
                    "expected regular report file: {name}"
                )));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }

    let result = run();
    if let Err(error) = &result {
        let mut failures = Vec::new();
        for name in PRODUCTS {
            let path = directory.join(name);
            let saved = previous.path().join(name);
            let restore = match fs::rename(saved, &path) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    match fs::remove_file(path) {
                        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                        other => other,
                    }
                }
                other => other,
            };

            if let Err(reason) = restore {
                failures.push(format!("{name}: {reason}"));
            }
        }

        if !failures.is_empty() {
            let backup = previous.path().display().to_string();
            std::mem::forget(previous);
            return Err(io::Error::other(format!(
                "{error}. Recovery incomplete, previous files at {backup}: {}",
                failures.join(", ")
            )));
        }
    }
    result
}
