//! Copy complete evidence before cleanup; ZIP links themselves, never their referents.

use super::{manifest::Run, paths::Paths};
use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::{Command, Stdio};

fn copy(source: &Path, destination: &Path) -> io::Result<()> {
    let kind = fs::symlink_metadata(source)?.file_type();
    if kind.is_symlink() {
        symlink(fs::read_link(source)?, destination)?;
    } else if kind.is_dir() {
        fs::create_dir(destination)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy(&entry.path(), &destination.join(entry.file_name()))?;
        }
    } else if kind.is_file() {
        fs::copy(source, destination)?;
    } else {
        return Err(io::Error::other(format!(
            "cannot preserve special evidence file {}",
            source.display()
        )));
    }
    Ok(())
}

fn optional(source: &Path, destination: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(source) {
        Ok(_) => {
            copy(source, destination)?;
            Ok(true)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn plain_directory(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => Err(io::Error::other(format!(
            "not a plain evidence directory: {}",
            path.display()
        ))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// A kept directory can also contain partial diagnostics from an unsuccessful workload.
pub(super) fn collect(paths: &Paths, run: &mut Run) -> io::Result<bool> {
    let name = format!("run-{:03}", run.index);
    let destination = paths.directory.join(&name);
    let target = paths.worktree.join(".target");
    if !plain_directory(&target)? {
        return Ok(false);
    }
    if plain_directory(&target.join("stress"))? {
        run.captures = optional(
            &target.join("stress").join(name),
            &destination.join("captures"),
        )?;
    }
    if plain_directory(&target.join("logs"))? {
        run.harness = optional(
            &target.join("logs/bench-stress.log"),
            &destination.join("bench-stress.log"),
        )?;
        optional(&target.join("logs"), &destination.join("logs"))?;
    }

    let captures = destination.join("captures");
    if run.captures && plain_directory(&captures)? {
        return has_report(&captures);
    }
    Ok(false)
}

fn has_report(directory: &Path) -> io::Result<bool> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let meta = fs::symlink_metadata(entry.path())?;
        if meta.is_dir() {
            if has_report(&entry.path())? {
                return Ok(true);
            }
        } else if meta.is_file()
            && meta.len() > 0
            && matches!(
                entry.file_name().to_str(),
                Some("stress.phases.json" | "report.json" | "firefox-focus.md" | "desktop.md")
            )
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Build failures and warm workloads must not inherit another run's logs or timings.
pub(super) fn clear_logs(paths: &Paths) -> io::Result<()> {
    if !plain_directory(&paths.worktree.join(".target"))?
        || !plain_directory(&paths.worktree.join(".target/logs"))?
    {
        return Ok(());
    }
    fs::remove_dir_all(paths.worktree.join(".target/logs"))
}

pub(super) fn archive(paths: &Paths) -> io::Result<()> {
    let partial = paths.archive.with_extension("zip.partial");
    let output = Command::new("python3")
        .args(["-c", ZIP])
        .arg(&partial)
        .arg(&paths.directory)
        .stdin(Stdio::null())
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "ZIP failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    fs::File::open(&partial)?.sync_all()?;
    fs::rename(partial, &paths.archive)
}

// Python is already a dev-shell dependency. The code is constant; paths are argv,
// and os.walk does not traverse symlinked directories. ZIP64 permits large traces.
const ZIP: &str = r#"
import os
import stat
import sys
import zipfile

destination, root = sys.argv[1:]
parent = os.path.dirname(root)
def fail(error):
    raise error

with zipfile.ZipFile(destination, 'x', zipfile.ZIP_DEFLATED,
                     allowZip64=True, strict_timestamps=False) as archive:
    for directory, folders, files in os.walk(root, followlinks=False, onerror=fail):
        for name in sorted(folders + files):
            path = os.path.join(directory, name)
            member = os.path.relpath(path, parent)
            if os.path.islink(path):
                info = zipfile.ZipInfo(member)
                info.create_system = 3
                info.external_attr = (stat.S_IFLNK | 0o777) << 16
                archive.writestr(info, os.fsencode(os.readlink(path)))
            else:
                archive.write(path, member)
"#;
