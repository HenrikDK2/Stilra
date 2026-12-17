//! Check the stress ZIP archive against the manifest and the saved run artifacts.

use crate::ensure;
use crate::jv::same;
use std::path::{Path, PathBuf};
use std::process::Command;
use stilra_tool_common::Result;
use stilra_tool_common::json::Json;

fn member_bytes(archive: &Path, member: &str) -> Result<Vec<u8>> {
    let escaped: String = member
        .chars()
        .flat_map(|c| {
            if "*?[]\\".contains(c) {
                vec!['\\', c]
            } else {
                vec![c]
            }
        })
        .collect();
    let done = Command::new("unzip")
        .arg("-p")
        .arg(archive)
        .arg(escaped)
        .output()
        .map_err(|error| format!("unzip: {error}"))?;
    ensure!(done.status.success(), "archive lacks {member}");

    Ok(done.stdout)
}

pub fn verify_archive(directory: &Path, manifest: &Json, artifacts: &[PathBuf]) -> Result<()> {
    let archive = directory.with_extension("zip");
    let tested = Command::new("unzip")
        .arg("-tq")
        .arg(&archive)
        .output()
        .map_err(|error| format!("unzip: {error}"))?;
    ensure!(
        tested.status.success(),
        "corrupt archive {}",
        archive.display()
    );
    let name = directory
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stored = Json::parse(&String::from_utf8_lossy(&member_bytes(
        &archive,
        &format!("{name}/manifest.json"),
    )?))?;
    ensure!(same(&stored, manifest), "archived manifest differs");

    for path in artifacts {
        let relative = path
            .strip_prefix(directory)
            .map_err(|_| format!("{} is outside the run", path.display()))?;
        let member = format!("{name}/{}", relative.display());
        let saved = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
        ensure!(
            member_bytes(&archive, &member)? == saved,
            "archived {member} differs"
        );
    }

    Ok(())
}
