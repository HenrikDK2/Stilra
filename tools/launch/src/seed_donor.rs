//! Copy a donor worktree's build units into a staging directory, keeping only what a worktree
//! can reuse, then rebase their fingerprints.

use crate::seed_dep_info::{
    Inputs, Res, bad, dep_hashes, files_where, mtime_ns, resolve, set_times, subdirs,
};

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File, TryLockError};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub type Packages = BTreeMap<String, PathBuf>;

/// Keep local metadata-only targets and the host units they depend on.
fn check_units(build: &Path, workspace: &Packages) -> HashMap<PathBuf, BTreeSet<String>> {
    let mut entries: HashMap<u64, (PathBuf, Vec<u64>)> = HashMap::new();
    let mut pending = Vec::new();

    for package in subdirs(build) {
        for unit in subdirs(&package) {
            for metadata in files_where(&unit.join("fingerprint"), |name| name.ends_with(".json")) {
                let parsed = (|| {
                    let sum = fs::read_to_string(metadata.with_extension("")).ok()?;
                    let bytes: Vec<u8> = (0..sum.trim().len() / 2)
                        .map(|i| u8::from_str_radix(&sum.trim()[2 * i..2 * i + 2], 16))
                        .collect::<Result<_, _>>()
                        .ok()?;
                    let mut raw = [0u8; 8];
                    raw.get_mut(..bytes.len())?.copy_from_slice(&bytes);

                    Some((
                        u64::from_le_bytes(raw),
                        dep_hashes(&fs::read_to_string(&metadata).ok()?)?,
                    ))
                })();
                let Some((checksum, deps)) = parsed else {
                    continue;
                };

                entries.insert(checksum, (unit.clone(), deps));
                let name = package
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let outputs: Vec<PathBuf> = files_where(&unit.join("out"), |_| true);
                let suffix = |p: &PathBuf| p.extension().map(|e| e.to_string_lossy().into_owned());

                if workspace.contains_key(&name)
                    && unit.join("out").is_dir()
                    && outputs
                        .iter()
                        .any(|p| suffix(p).as_deref() == Some("rmeta"))
                    && outputs
                        .iter()
                        .all(|p| matches!(suffix(p).as_deref(), Some("rmeta" | "d")))
                {
                    pending.push(checksum);
                }
            }
        }
    }

    let mut seen = BTreeSet::new();
    let mut keep: HashMap<PathBuf, BTreeSet<String>> =
        HashMap::from([(build.to_path_buf(), BTreeSet::new())]);

    while let Some(checksum) = pending.pop() {
        let Some((unit, deps)) = entries.get(&checksum) else {
            continue;
        };

        if !seen.insert(checksum) {
            continue;
        }

        let parent = unit.parent().unwrap_or(build);
        let file = |p: &Path| {
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };

        keep.entry(build.to_path_buf())
            .or_default()
            .insert(file(parent));
        keep.entry(parent.to_path_buf())
            .or_default()
            .insert(file(unit));
        pending.extend(deps);
    }

    keep
}

/// `shutil.copytree(symlinks=True, copy2)` with an ignore map; false when a symlink is met.
fn copy_tree(src: &Path, dst: &Path, keep: &HashMap<PathBuf, BTreeSet<String>>) -> Res<bool> {
    fs::create_dir_all(dst)?;

    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();

        if keep
            .get(src)
            .is_some_and(|only| !only.contains(&*name.to_string_lossy()))
        {
            continue;
        }

        let (from, to) = (entry.path(), dst.join(&name));
        let kind = entry.file_type()?;

        if kind.is_symlink() {
            return Ok(false);
        } else if kind.is_dir() {
            if !copy_tree(&from, &to, keep)? {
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
) {
    for package in donor.keys() {
        for unit in subdirs(&build.join(package)) {
            for stale in files_where(&unit.join("fingerprint"), |n| {
                n.starts_with("run-build-script-")
            }) {
                let _ = fs::remove_file(stale);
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
                    let _ = fs::remove_dir_all(&unit);
                    break;
                }
            }
        }
    }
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

    // A dev build can occupy gigabytes without providing Clippy metadata: follow Cargo's stored
    // dependency hashes so host tools stay available.
    let keep = if profile == "debug" {
        check_units(&build, donor_packages)
    } else {
        HashMap::new()
    };

    if profile == "debug" && keep.get(&build).is_none_or(BTreeSet::is_empty) {
        return Ok(false);
    }

    if !copy_tree(&build, staged, &keep)? {
        fs::remove_dir_all(staged)?;

        return Ok(false);
    }

    let mut inputs = Inputs::new(primary, worktree);
    rebase_fingerprints(staged, &mut inputs, donor_packages, local, roots);

    if subdirs(staged)
        .iter()
        .all(|package| subdirs(package).is_empty())
    {
        fs::remove_dir_all(staged)?;

        return Ok(false);
    }

    Ok(true)
}
