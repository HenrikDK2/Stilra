//! `stilra-dev seed-target`: seed an empty worktree `.target` from other local Cargo build caches
//! (port of `scripts/dev/seed-target.py`). Failures only skip the seed; they never fail the shell.

use crate::seed_dep_info::{Res, mtime_ns, resolve, set_times};
use crate::seed_donor::{Context, Packages, copy_donor};
use std::fs::{self, File};
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

fn git(root: &Path, args: &[&str]) -> Res<Vec<u8>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .stderr(Stdio::null())
        .output()?;

    if !output.status.success() {
        return Err(io::Error::other("git failed"));
    }

    Ok(output.stdout)
}

fn trimmed(bytes: Vec<u8>) -> PathBuf {
    let end = bytes.iter().rposition(|b| *b != b'\n').map_or(0, |i| i + 1);

    PathBuf::from(std::ffi::OsString::from_vec(bytes[..end].to_vec()))
}

fn packages(root: &Path) -> Res<Packages> {
    let listed = git(root, &["ls-files", "-z", "--", "**/Cargo.toml"])?;
    let mut found = Packages::new();

    for path in listed.split(|b| *b == 0).filter(|p| !p.is_empty()) {
        let manifest = Path::new(std::ffi::OsStr::from_bytes(path));
        let text = fs::read_to_string(root.join(manifest))?;

        if let Some(name) = package_name(&text) {
            found.insert(
                name.into(),
                manifest.parent().unwrap_or(Path::new("")).into(),
            );
        }
    }

    Ok(found)
}

struct Staging(PathBuf);

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn seed(donors: &[&Path], ctx: &Context, profile: &str, existing: Option<&Path>) -> Res<()> {
    let target = ctx.worktree.join(".target");
    let destination = target.join(profile);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let staging = Staging(target.join(format!(".seed-{stamp:x}-{}", std::process::id())));
    fs::create_dir(&staging.0)?;
    let staged_profile = staging.0.join(profile);
    let build = staged_profile.join("build");

    for root in donors {
        let donor_packages = packages(root)?;

        match copy_donor(root, ctx, profile, &build, &donor_packages) {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                // The donor may be cleaned while the worktree is opening.
                let _ = fs::remove_dir_all(&build);
                continue;
            }
            other => other?,
        }

        if !build.exists() {
            continue;
        }

        match existing {
            None => fs::rename(&staged_profile, &destination)?,
            Some(existing) => {
                let previous = staging.0.join("previous");
                fs::rename(existing, &previous)?;

                if let Err(error) = fs::rename(&build, existing) {
                    fs::rename(&previous, existing)?;

                    return Err(error);
                }
            }
        }

        return Ok(());
    }

    Ok(())
}

fn refresh_flow(donor: &Path, ctx: &Context) -> Res<()> {
    let profile = ctx.worktree.join(".target/flow");
    let build = profile.join("build");
    let lock_path = profile.join(".cargo-build-lock");

    if !lock_path.is_file() || !build.is_dir() || resolve(&build) != build {
        return Ok(());
    }

    let lock = File::open(&lock_path)?;
    lock.lock().map_err(|_| io::ErrorKind::WouldBlock)?;

    seed(&[donor], ctx, "flow", Some(&build))
}

/// Prefer a same-commit flow cache to main's broader gate graphs.
fn sibling_donor(primary: &Path, worktree: &Path, entries: &[Vec<u8>]) -> Res<Option<PathBuf>> {
    let head = git(worktree, &["rev-parse", "HEAD"])?;
    let wanted = [b"HEAD ".as_slice(), head.trim_ascii()].concat();
    let (mut siblings, mut root): (Vec<(i128, PathBuf)>, Option<PathBuf>) = (Vec::new(), None);

    for entry in entries {
        if let Some(path) = entry.strip_prefix(b"worktree ") {
            root = Some(PathBuf::from(std::ffi::OsStr::from_bytes(path)));
        } else if *entry == wanted
            && root
                .as_deref()
                .is_some_and(|r| r != primary && r != worktree)
        {
            let profile = root.clone().unwrap_or_default().join(".target/flow");

            if !profile.join(".cargo-build-lock").is_file() {
                continue;
            }

            if let Ok(meta) = fs::metadata(profile.join("build")) {
                siblings.push((mtime_ns(&meta), root.clone().unwrap_or_default()));
            }
        }
    }

    Ok(siblings.into_iter().max().map(|(_, root)| root))
}

fn seed_worktree() -> Res<()> {
    let cold = [
        "CARGO_TARGET_DIR",
        "CARGO_BUILD_TARGET_DIR",
        "CARGO_BUILD_BUILD_DIR",
        "WM_COLD_TARGET",
    ];

    if cold.iter().any(|name| std::env::var_os(name).is_some()) {
        return Ok(());
    }

    let cwd = std::env::current_dir()?;
    let worktree = resolve(&trimmed(git(&cwd, &["rev-parse", "--show-toplevel"])?));
    let common = trimmed(git(
        &worktree,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?);
    let primary = resolve(common.parent().unwrap_or(Path::new("/")));

    if common.file_name().is_none_or(|n| n != ".git") || primary == worktree {
        return Ok(());
    }

    let target = worktree.join(".target");

    if resolve(&target) != target {
        return Ok(());
    }

    fs::create_dir_all(&target)?;
    // Lock the directory itself so a cold fallback leaves no marker. Another developer shell
    // must finish seeding before its Cargo command can start.
    let lock = File::open(&target)?;
    lock.lock()?;
    let stamp = target.join(".seed-head");
    let head = trimmed(git(
        &worktree,
        &["rev-parse", "--path-format=absolute", "--git-path", "HEAD"],
    )?);
    let head_meta = fs::metadata(head)?;
    let head_time = mtime_ns(&head_meta);
    let populated = fs::read_dir(&target)?.next().is_some();
    let touch = |path: &Path| -> Res<()> {
        File::create(path)?;

        set_times(path, head_time, head_time)
    };

    if populated && fs::metadata(&stamp).map_or(true, |m| mtime_ns(&m) >= head_time) {
        if !stamp.exists() {
            touch(&stamp)?;
        }

        return Ok(());
    }

    let local = packages(&worktree)?;
    let listing = git(&worktree, &["worktree", "list", "--porcelain", "-z"])?;
    let entries: Vec<Vec<u8>> = listing.split(|b| *b == 0).map(<[u8]>::to_vec).collect();
    let own = [b"worktree ".as_slice(), worktree.as_os_str().as_bytes()].concat();
    let roots: Vec<Vec<u8>> = entries
        .iter()
        .filter(|e| e.starts_with(b"worktree ") && **e != own)
        .map(|e| e[9..].to_vec())
        .collect();
    let ctx = Context {
        worktree: &worktree,
        local: &local,
        roots: &roots,
    };

    let sibling = sibling_donor(&primary, &worktree, &entries)?;

    if populated {
        if let Some(donor) = &sibling {
            refresh_flow(donor, &ctx)?;
        }
    } else {
        let donors: Vec<&Path> = sibling
            .iter()
            .map(PathBuf::as_path)
            .chain([primary.as_path()])
            .collect();
        seed(&donors, &ctx, "flow", None)?;
        seed(&[primary.as_path()], &ctx, "debug", None)?;
    }

    if fs::read_dir(&target)?.next().is_some() {
        touch(&stamp)?;
    }

    Ok(())
}

pub fn run(_args: &[String]) -> ExitCode {
    match seed_worktree() {
        Err(error) if error.kind() != io::ErrorKind::WouldBlock => {
            eprintln!("Cargo cache seed skipped: {error}");
        }
        _ => {}
    }

    ExitCode::SUCCESS
}

/// `name` of the `[package]` table; the manifest syntax beyond that is Cargo's business.
fn package_name(manifest: &str) -> Option<&str> {
    let mut inside = false;

    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[package]";
        } else if inside && let Some(rest) = line.strip_prefix("name") {
            let value = rest.trim_start().strip_prefix('=')?.trim();

            return value.strip_prefix('"')?.split('"').next();
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::package_name;

    #[test]
    fn package_name_reads_only_the_package_table() {
        let text = concat!(
            "[workspace]\nname = \"no\"\n[package]\nversion.workspace = true\n",
            "name = \"yes\"\n[dependencies]\nname = \"no\"\n"
        );

        assert_eq!(package_name(text), Some("yes"));
        assert_eq!(package_name("[workspace]\nmembers = []\n"), None);
    }
}
