//! The logs of the last failed gate, in a folder that only the next failed gate replaces: every
//! run writes over the logs themselves, a repeat to look into a failure too.

use super::gate_summary::Stage;
use crate::common::{Result, persist::Scratch};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const FOLDER: &str = "failed-gate";

/// Copies the stage logs of the failed gate that began at `start`, its summary and the test logs
/// it wrote, all from `logs`. Returns the folder.
pub fn keep(logs: &Path, stages: &[(String, Stage)], start: SystemTime) -> Result<PathBuf> {
    let folder = logs.join(FOLDER);
    let failed = |e: std::io::Error| format!("{}: {e}", folder.display());

    let lock = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(logs.join(".failed-gate.lock"))
        .map_err(failed)?;
    lock.lock().map_err(failed)?;
    let backup = logs.join(".failed-gate-previous");
    if backup.try_exists().map_err(failed)? {
        if folder.try_exists().map_err(failed)? {
            fs::remove_dir_all(&backup).map_err(failed)?;
        } else {
            fs::rename(&backup, &folder).map_err(failed)?;
        }
    }

    let scratch = Scratch::new(logs, ".failed-gate-stage").map_err(failed)?;
    let mut kept: Vec<PathBuf> = stages
        .iter()
        .filter_map(|(_, stage)| stage.log.clone())
        .collect();
    kept.push(logs.join("gate-summary.log"));

    for entry in fs::read_dir(logs).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let name = entry.file_name();
        let written = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .map_err(failed)?;

        if name.to_string_lossy().starts_with("test-crates") && written >= start {
            kept.push(entry.path());
        }
    }

    for log in kept {
        if let Some(name) = log.file_name() {
            fs::copy(&log, scratch.path().join(name))
                .map_err(|e| format!("{}: {e}", log.display()))?;
        }
    }

    let previous = folder.try_exists().map_err(failed)?;
    if previous {
        fs::rename(&folder, &backup).map_err(failed)?;
    }

    if let Err(error) = fs::rename(scratch.path(), &folder) {
        if previous {
            fs::rename(&backup, &folder).map_err(|restore| {
                format!(
                    "{error}; previous evidence remains at {}: {restore}",
                    backup.display()
                )
            })?;
        }

        return Err(failed(error));
    }

    if previous {
        fs::remove_dir_all(&backup).map_err(failed)?;
    }
    Ok(folder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::testing::TempDir;

    #[test]
    fn failed_log_copy_preserves_previous_failure_evidence() {
        let temp = TempDir::new("gate-evidence");
        let previous = temp.write("failed-gate/gate-summary.log", "previous");
        let stage = Stage {
            code: 23,
            seconds: 1.0,
            log: Some(temp.join("missing.log")),
            note: String::new(),
        };
        temp.write("gate-summary.log", "new");
        assert!(keep(temp.path(), &[("tests".into(), stage)], SystemTime::now()).is_err());
        assert_eq!(fs::read_to_string(previous).unwrap(), "previous");
    }
}
