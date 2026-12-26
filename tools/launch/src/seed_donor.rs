//! Copy a donor worktree's build units into a staging directory, keeping only what a worktree
//! can reuse, then rebase their fingerprints.

use crate::seed_dep_info::{Inputs, Res, bad, files_where, mtime_ns, resolve, set_times, subdirs};

use std::collections::BTreeMap;
use std::fs::{self, File, TryLockError};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub type Packages = BTreeMap<String, PathBuf>;

/// `shutil.copytree(symlinks=True, copy2)`; false when a symlink is met.
fn copy_tree(src: &Path, dst: &Path) -> Res<bool> {
    fs::create_dir_all(dst)?;

    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let (from, to) = (entry.path(), dst.join(entry.file_name()));
        let kind = entry.file_type()?;

        if kind.is_symlink() {
            return Ok(false);
        } else if kind.is_dir() {
            if !copy_tree(&from, &to)? {
                return Ok(false);
            }
        } else {
            fs::copy(&from, &to)?;
            let meta = fs::metadata(&from)?;
            set_times(
                &to,
                i128::from(meta.atime()) * 1_000_000_000 + i128::from(meta.atime_nsec()),
                mtime_ns(&meta),
            )?;
        }
    }

    let meta = fs::metadata(src)?;

    set_times_dir(dst, &meta).map(|()| true)
}

fn set_times_dir(path: &Path, meta: &fs::Metadata) -> Res<()> {
    let atime = i128::from(meta.atime()) * 1_000_000_000 + i128::from(meta.atime_nsec());
    let times = fs::FileTimes::new()
        .set_accessed(super::seed_dep_info::system_time(atime))
        .set_modified(super::seed_dep_info::system_time(mtime_ns(meta)));

    File::open(path)?.set_times(times)
}

fn rebase_fingerprints(
    build: &Path,
    inputs: &mut Inputs,
    donor: &Packages,
    local: &Packages,
    roots: &[Vec<u8>],
) -> Res<()> {
    for package in donor.keys() {
        for unit in subdirs(&build.join(package)) {
            for stale in files_where(&unit.join("fingerprint"), |n| {
                n.starts_with("run-build-script-")
            }) {
                fs::remove_file(stale)?;
            }
        }
    }

    for package_dir in subdirs(build) {
        let name = package_dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let Some(package) = donor.get(&name) else {
            continue;
        };

        for unit in subdirs(&package_dir) {
            for info in files_where(&unit.join("fingerprint"), |n| n.starts_with("dep-")) {
                let outcome = (|| -> Res<()> {
                    if local.get(&name) != Some(package) {
                        return Err(bad("package moved"));
                    }

                    embeds_donor_path(&unit, roots)?;

                    inputs.rebase_dep_info(&info, package)
                })();

                if outcome.is_err() {
                    fs::remove_dir_all(&unit)?;
                    break;
                }
            }
        }
    }

    Ok(())
}

/// Cargo drops some compiler-supplied env dependencies from its own dep-info, including paths that
/// Rust code can embed with `env!()`: a unit that embeds a donor path cannot be reused.
fn embeds_donor_path(unit: &Path, roots: &[Vec<u8>]) -> Res<()> {
    for rustc_info in files_where(&unit.join("out"), |n| n.ends_with(".d")) {
        let found = fs::read(rustc_info)?
            .split(|b| *b == b'\n')
            .any(|line| line.starts_with(b"# env-dep:") && roots.iter().any(|r| contains(line, r)));

        if found {
            return Err(bad("compiler embedded donor path"));
        }
    }

    Ok(())
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

/// What a worktree seed needs to know about itself.
pub struct Context<'a> {
    pub worktree: &'a Path,
    pub local: &'a Packages,
    pub roots: &'a [Vec<u8>],
}

/// True when reusable units were staged; `WouldBlock` when the donor is building.
pub fn copy_donor(
    primary: &Path,
    ctx: &Context,
    profile: &str,
    staged: &Path,
    donor_packages: &Packages,
) -> Res<bool> {
    let (worktree, local, roots) = (ctx.worktree, ctx.local, ctx.roots);
    let donor = primary.join(".target").join(profile);
    let build = donor.join("build");

    if !build.is_dir() || resolve(&build) != build {
        return Ok(false);
    }

    // Cargo holds this lock while it updates build units. Open read-only so seeding cannot
    // create a lock file or write into the donor.
    let lock = File::open(donor.join(".cargo-build-lock"))?;
    lock.try_lock().map_err(|e| match e {
        TryLockError::WouldBlock => io::ErrorKind::WouldBlock.into(),
        TryLockError::Error(error) => error,
    })?;

    if !copy_tree(&build, staged)? {
        fs::remove_dir_all(staged)?;

        return Ok(false);
    }

    let mut inputs = Inputs::new(primary, worktree);
    rebase_fingerprints(staged, &mut inputs, donor_packages, local, roots)?;

    if subdirs(staged)
        .iter()
        .all(|package| subdirs(package).is_empty())
    {
        fs::remove_dir_all(staged)?;

        return Ok(false);
    }

    Ok(true)
}
