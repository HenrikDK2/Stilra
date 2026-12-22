//! The logs of the last failed gate, in a folder that only the next failed gate replaces: every
//! run writes over the logs themselves, a repeat to look into a failure too.

use super::gate_summary::Stage;
use crate::common::Result;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const FOLDER: &str = "failed-gate";

/// Copies the stage logs of the failed gate that began at `start`, its summary and the test logs
/// it wrote, all from `logs`. Returns the folder.
pub fn keep(logs: &Path, stages: &[(String, Stage)], start: SystemTime) -> Result<PathBuf> {
    let folder = logs.join(FOLDER);
    let failed = |e: std::io::Error| format!("{}: {e}", folder.display());

    if folder.exists() {
        fs::remove_dir_all(&folder).map_err(failed)?;
    }

    fs::create_dir_all(&folder).map_err(failed)?;
    let mut kept: Vec<PathBuf> = stages
        .iter()
        .filter_map(|(_, stage)| stage.log.clone())
        .collect();
    kept.push(logs.join("gate-summary.log"));

    for entry in fs::read_dir(logs).map_err(failed)?.flatten() {
        let name = entry.file_name();
        let written = entry.metadata().and_then(|meta| meta.modified());

        if name.to_string_lossy().starts_with("test-crates")
            && written.is_ok_and(|time| time >= start)
        {
            kept.push(entry.path());
        }
    }

    for log in kept {
        if let Some(name) = log.file_name() {
            fs::copy(&log, folder.join(name)).map_err(|e| format!("{}: {e}", log.display()))?;
        }
    }

    Ok(folder)
}
