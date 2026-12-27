//! Validate cloud package readiness and publish a complete collection.

use super::{Outcome, is_executable};
use std::fs::{self, File};
use std::path::Path;

pub(super) fn installed(mode: &str, root: &Path) -> bool {
    if mode == "native" {
        return is_executable(&root.join("usr/bin/mold"))
            && File::open(root.join("usr/share/vulkan/icd.d/lvp_icd.json")).is_ok();
    }

    is_executable(&root.join("usr/bin/bsdtar"))
        && is_executable(&root.join("usr/bin/qemu-system-x86_64"))
        && fs::read_dir(root.join("boot")).is_ok_and(|mut entries| {
            entries.any(|entry| {
                entry.is_ok_and(|entry| {
                    entry
                        .file_name()
                        .to_str()
                        .is_some_and(|name| name.starts_with("vmlinuz-"))
                        && entry.path().is_file()
                        && File::open(entry.path()).is_ok()
                })
            })
        })
}

pub(super) fn ready(mode: &str, dest: &Path) -> bool {
    dest.join(".complete").is_file() && installed(mode, dest)
}

pub(super) fn publish(local: &Path, dest: &Path, cache: &Path) -> Outcome<()> {
    let report = |e| {
        eprintln!("cloud-packages: {}: {e}", dest.display());
        1u8
    };
    if !dest.try_exists().map_err(report)? {
        return fs::rename(local, dest).map_err(report);
    }

    let previous =
        crate::common::persist::Scratch::new(cache, ".incomplete-packages").map_err(report)?;
    let backup = previous.path().join("previous");
    fs::rename(dest, &backup).map_err(report)?;
    if let Err(error) = fs::rename(local, dest) {
        if let Err(restore) = fs::rename(&backup, dest) {
            eprintln!(
                "cloud-packages: previous files retained at {}: {restore}",
                backup.display()
            );
            std::mem::forget(previous);
        }

        return Err(report(error));
    }
    Ok(())
}

#[cfg(test)]
mod readiness_tests {
    use super::*;
    use crate::common::testing::TempDir;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn old_marker_cannot_hide_a_removed_cloud_prerequisite() {
        let temp = TempDir::new("cloud-prerequisites");
        temp.write(".complete", "");
        assert!(!ready("native", temp.path()));
        let mold = temp.write("usr/bin/mold", "fixture");
        fs::set_permissions(mold, fs::Permissions::from_mode(0o755)).unwrap();
        let mesa = temp.write("usr/share/vulkan/icd.d/lvp_icd.json", "{}");
        assert!(ready("native", temp.path()));
        fs::remove_file(mesa).unwrap();
        assert!(!ready("native", temp.path()));
    }
}
