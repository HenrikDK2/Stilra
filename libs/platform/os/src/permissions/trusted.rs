//! Privileged helper paths may only traverse entries protected from non-root writes.

use std::{
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
    process::Command,
};

/// Prepare pkexec for an installed helper using the system authentication agent.
/// The caller verifies the helper path and supplies its arguments and streams. The helper
/// gets the signal mask this process was started with.
pub fn pkexec() -> Option<Command> {
    pkexec_with(verified_tool)
}

fn pkexec_with(mut verify: impl FnMut(&Path) -> io::Result<PathBuf>) -> Option<Command> {
    let path = ["/run/wrappers/bin/pkexec", "/usr/bin/pkexec"]
        .into_iter()
        .find_map(|path| verify(Path::new(path)).ok())?;
    let mut command = Command::new(path);
    command.arg("--disable-internal-agent");
    stilra_sys::event::restore_signals_in_child(&mut command);
    Some(command)
}

pub(super) fn find_tool(name: &str) -> io::Result<PathBuf> {
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .filter(|path| path.is_absolute())
        .map(|path| path.join(name))
        .find(|path| path.is_file())
        .ok_or_else(|| io::Error::other(format!("Could not find {name}")))
}

pub(super) fn is_trusted_mode(uid: u32, mode: u32) -> bool {
    uid == 0 && mode & 0o022 == 0
}

fn nix_build_group() -> Option<u32> {
    fs::read_to_string("/etc/group")
        .ok()?
        .lines()
        .find_map(|line| {
            let mut fields = line.split(':');

            if fields.next()? == "nixbld" {
                fields.nth(1)?.parse().ok()
            } else {
                None
            }
        })
}

fn trusted_dir_mode(path: &Path, uid: u32, gid: u32, mode: u32, nixbld: Option<u32>) -> bool {
    uid == 0
        && mode & 0o170000 == 0o040000
        && (is_trusted_mode(uid, mode)
            || path == Path::new("/nix/store") && mode & 0o7777 == 0o1775 && nixbld == Some(gid))
}

/// The Nix store is the sole writable-directory exception. Its sticky bit protects
/// existing root-owned children; callers must check the owner of every child.
pub(super) fn trusted_dir(path: &Path, item: &fs::Metadata) -> bool {
    let nixbld = if path == Path::new("/nix/store") && item.mode() & 0o022 != 0 {
        nix_build_group()
    } else {
        None
    };

    trusted_dir_mode(path, item.uid(), item.gid(), item.mode(), nixbld)
}

fn trusted_dir_chain(dir: &Path) -> bool {
    dir.ancestors()
        .all(|path| fs::symlink_metadata(path).is_ok_and(|item| trusted_dir(path, &item)))
}

fn refuse() -> io::Error {
    io::Error::other("Could not verify the system helper")
}

/// Resolve every link hop from a verified directory. Canonicalizing only the
/// final target would miss mutable intermediate symlinks.
fn resolve_helper(mut base: PathBuf, path: &Path, links: &mut u8) -> io::Result<PathBuf> {
    for component in path.components() {
        match component {
            Component::RootDir => base = PathBuf::from("/"),
            Component::CurDir => {}
            Component::ParentDir => {
                if !trusted_dir(&base, &fs::symlink_metadata(&base)?) {
                    return Err(refuse());
                }

                base.pop();
            }
            Component::Normal(name) => {
                if !trusted_dir(&base, &fs::symlink_metadata(&base)?) {
                    return Err(refuse());
                }

                let candidate = base.join(name);
                let item = fs::symlink_metadata(&candidate)?;

                if item.uid() != 0 {
                    return Err(refuse());
                }

                if item.is_symlink() {
                    *links = links.checked_sub(1).ok_or_else(refuse)?;
                    base = resolve_helper(base, &fs::read_link(candidate)?, links)?;
                } else {
                    let trusted = if item.is_dir() {
                        trusted_dir(&candidate, &item)
                    } else {
                        is_trusted_mode(item.uid(), item.mode())
                    };

                    if !trusted {
                        return Err(refuse());
                    }

                    base = candidate;
                }
            }
            Component::Prefix(_) => return Err(refuse()),
        }
    }

    Ok(base)
}

/// Keep the verified directory and original helper name for multicall binaries,
/// but check every component that the retained name can actually traverse.
pub fn verified_tool(tool: &Path) -> io::Result<PathBuf> {
    let name = tool.file_name().ok_or_else(refuse)?;
    if !tool.is_absolute() {
        return Err(refuse());
    }

    // Verify the supplied chain before following it. Canonicalizing first
    // would hide a mutable parent redirecting to a different trusted tool.
    let mut links = 40;
    let parent = resolve_helper(
        PathBuf::from("/"),
        tool.parent().ok_or_else(refuse)?,
        &mut links,
    )?;

    if !trusted_dir_chain(&parent) {
        return Err(refuse());
    }

    let target = resolve_helper(parent.clone(), Path::new(name), &mut links)?;
    let item = fs::symlink_metadata(target)?;

    if !item.is_file() || !is_trusted_mode(item.uid(), item.mode()) {
        return Err(refuse());
    }

    Ok(parent.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkexec_uses_only_verified_system_candidates_and_an_external_agent() {
        let mut seen = Vec::new();
        let command = pkexec_with(|path| {
            seen.push(path.to_owned());
            if path == Path::new("/usr/bin/pkexec") {
                Ok("/resolved/pkexec".into())
            } else {
                Err(io::ErrorKind::PermissionDenied.into())
            }
        })
        .unwrap();
        assert_eq!(
            seen,
            [
                Path::new("/run/wrappers/bin/pkexec"),
                Path::new("/usr/bin/pkexec")
            ]
        );
        assert_eq!(command.get_program(), "/resolved/pkexec");
        assert!(command.get_args().eq(["--disable-internal-agent"]));
        assert!(pkexec_with(|_| Err(io::ErrorKind::PermissionDenied.into())).is_none());
    }

    #[test]
    fn only_root_owned_sticky_nix_store_with_build_group_is_trusted() {
        let store = Path::new("/nix/store");
        let build_group = Some(30000);

        assert!(trusted_dir_mode(store, 0, 30000, 0o41775, build_group));
        assert!(!trusted_dir_mode(store, 0, 30000, 0o41777, build_group));
        assert!(!trusted_dir_mode(store, 0, 30000, 0o40775, build_group));
        assert!(!trusted_dir_mode(store, 1000, 30000, 0o41775, build_group));
        assert!(!trusted_dir_mode(store, 0, 30001, 0o41775, build_group));
        assert!(!trusted_dir_mode(store, 0, 30000, 0o41775, None));
        assert!(!trusted_dir_mode(
            Path::new("/tmp"),
            0,
            30000,
            0o41775,
            build_group
        ));
    }
}
