//! Copy only worktree files, preserving symlinks and modes without traversing links.

use crate::changed;
use std::collections::BTreeSet;
use std::fs::{self, Metadata, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Component, Path, PathBuf};

pub(crate) type Files = BTreeSet<PathBuf>;

const MANIFEST: &str = ".kit-files";

fn error(path: &Path) -> impl Fn(io::Error) -> String + '_ {
    move |error| format!("{}: {error}", path.display())
}

fn metadata(path: &Path) -> Result<Option<Metadata>, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(cause) => Err(error(path)(cause)),
    }
}

fn safe(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && !path.starts_with(".git")
        && !path.starts_with(MANIFEST)
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

/// Return false when a parent is missing or is itself a file/link, including a replaced directory.
fn parents(root: &Path, path: &Path, create: bool) -> Result<bool, String> {
    if !safe(path) {
        return Err(format!("invalid snapshot path {:?}", path));
    }

    let mut parent = root.to_owned();
    for component in path.parent().into_iter().flat_map(Path::components) {
        parent.push(component);
        match metadata(&parent)? {
            Some(meta) if meta.is_dir() => {}
            Some(_) => return Ok(false),
            None if create => fs::create_dir(&parent).map_err(error(&parent))?,
            None => return Ok(false),
        }
    }
    Ok(true)
}

pub(crate) fn listed(root: &Path) -> Result<Files, String> {
    let output = changed::git(
        root,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
    )?;
    let mut files = Files::new();
    for path in changed::paths(&output) {
        if parents(root, path, false)?
            && metadata(&root.join(path))?.is_some_and(|meta| !meta.is_dir())
        {
            files.insert(path.to_owned());
        }
    }
    Ok(files)
}

fn earlier(copy: &Path) -> Result<Files, String> {
    let path = copy.join(MANIFEST);
    let bytes = match metadata(&path)? {
        None => return Ok(Files::new()),
        Some(meta) if meta.is_file() => fs::read(&path).map_err(error(&path))?,
        _ => {
            return Err(format!(
                "{} is not a regular snapshot manifest",
                path.display()
            ));
        }
    };

    if bytes.is_empty() || bytes.contains(&0) {
        return Ok(changed::paths(&bytes).map(Path::to_owned).collect());
    }

    // Older versions wrote one UTF-8 path per line.
    Ok(String::from_utf8(bytes)
        .map_err(|error| error.to_string())?
        .lines()
        .map(PathBuf::from)
        .collect())
}

fn save(copy: &Path, files: &Files) -> Result<(), String> {
    let mut bytes = Vec::new();
    for path in files {
        if !safe(path) {
            return Err(format!("invalid snapshot path {:?}", path));
        }

        bytes.extend_from_slice(path.as_os_str().as_encoded_bytes());
        bytes.push(0);
    }
    write(&copy.join(MANIFEST), |file| file.write_all(&bytes))
}

fn staging(path: &Path) -> PathBuf {
    path.with_file_name(format!(".kit-copy-{}.partial", std::process::id()))
}

fn write(path: &Path, produce: impl FnOnce(&mut fs::File) -> io::Result<()>) -> Result<(), String> {
    let staging = staging(path);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staging)
        .map_err(error(&staging))?;
    let result = produce(&mut file).and_then(|()| fs::rename(&staging, path));
    if result.is_err()
        && let Err(error) = fs::remove_file(&staging)
    {
        eprintln!("cleanup {}: {error}", staging.display());
    }
    result.map_err(error(path))
}

fn remove(copy: &Path, path: &Path) -> Result<(), String> {
    if !parents(copy, path, false)? {
        return Ok(());
    }

    let target = copy.join(path);
    match metadata(&target)? {
        Some(meta) if meta.is_dir() => return Ok(()),
        Some(_) => fs::remove_file(&target).map_err(error(&target))?,
        None => return Ok(()),
    }

    // Clean up directories from old tracked leaves only while they are empty.
    for directory in target.ancestors().skip(1).take_while(|dir| *dir != copy) {
        match fs::remove_dir(directory) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => break,
            Err(cause) => return Err(error(directory)(cause)),
        }
    }
    Ok(())
}

fn file(
    from: &Path,
    to: &Path,
    source: &Metadata,
    dest: Option<&Metadata>,
) -> Result<bool, String> {
    if source.is_symlink() {
        let link = fs::read_link(from).map_err(error(from))?;
        if dest.is_some_and(Metadata::is_symlink) && fs::read_link(to).map_err(error(to))? == link {
            return Ok(false);
        }

        let staging = staging(to);
        symlink(link, &staging).map_err(error(&staging))?;
        if let Err(cause) = fs::rename(&staging, to) {
            fs::remove_file(&staging).map_err(error(&staging))?;
            return Err(error(to)(cause));
        }
    } else if source.is_file() {
        let bytes = fs::read(from).map_err(error(from))?;
        if let Some(dest) = dest.filter(|dest| dest.is_file())
            && fs::read(to).map_err(error(to))? == bytes
            && source.permissions().mode() == dest.permissions().mode()
        {
            return Ok(false);
        }

        // Replace the inode also for mode-only changes to leave any old hard link alone.
        write(to, |file| {
            file.write_all(&bytes)?;
            file.set_permissions(source.permissions())
        })?;
    } else {
        return Err(format!(
            "{} is not a regular file or symlink",
            from.display()
        ));
    }
    Ok(true)
}

pub(crate) fn sync(from: &Path, copy: &Path, files: &Files) -> Result<usize, String> {
    fs::create_dir_all(copy).map_err(error(copy))?;
    if !metadata(copy)?.is_some_and(|meta| meta.is_dir()) {
        return Err(format!(
            "{} is not a plain snapshot directory",
            copy.display()
        ));
    }

    let old = earlier(copy)?;
    let mut present = Files::new();
    for path in files {
        if parents(from, path, false)? && metadata(&from.join(path))?.is_some() {
            present.insert(path.to_owned());
        }
    }

    // The union is written first so a retry can also remove files copied before a failure.
    save(copy, &old.union(&present).cloned().collect())?;
    for gone in old.difference(&present) {
        remove(copy, gone)?;
    }

    let mut written = 0;
    for path in &present {
        let source = from.join(path);
        let target = copy.join(path);
        if !parents(copy, path, true)? {
            return Err(format!("{} has a non-directory parent", target.display()));
        }

        let source_meta = metadata(&source)?
            .ok_or_else(|| format!("{} vanished during sync", source.display()))?;
        let target_meta = metadata(&target)?;
        if target_meta.as_ref().is_some_and(Metadata::is_dir) {
            fs::remove_dir(&target).map_err(error(&target))?;
        }

        written += usize::from(file(&source, &target, &source_meta, target_meta.as_ref())?);
    }

    save(copy, &present)?;
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStrExt as _;

    #[test]
    fn unusual_names_symlinks_modes_and_type_changes_survive_sync() {
        let dir = std::env::temp_dir().join(format!("kit-snapshot-{}", std::process::id()));
        let from = dir.join("from");
        let copy = dir.join("copy");
        fs::create_dir_all(from.join("folder")).unwrap();
        let odd = Path::new(std::ffi::OsStr::from_bytes(b"folder/a \n \xff"));
        fs::write(from.join(odd), "same").unwrap();
        let external = dir.join("outside");
        fs::create_dir(&external).unwrap();
        fs::write(external.join("keep"), "outside").unwrap();
        symlink(&external, from.join("relative")).unwrap();

        let paths = Files::from([odd.into(), "relative".into()]);
        assert_eq!(sync(&from, &copy, &paths).unwrap(), 2);
        assert!(copy.join("relative").is_symlink());
        fs::set_permissions(from.join(odd), fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(sync(&from, &copy, &paths).unwrap(), 1);
        assert_eq!(
            fs::metadata(copy.join(odd)).unwrap().permissions().mode() & 0o777,
            0o755
        );

        fs::remove_file(from.join(odd)).unwrap();
        fs::remove_dir(from.join("folder")).unwrap();
        symlink(&external, from.join("folder")).unwrap();
        fs::remove_file(from.join("relative")).unwrap();
        fs::write(from.join("relative"), "local").unwrap();
        let next = Files::from(["folder".into(), "relative".into()]);
        assert_eq!(sync(&from, &copy, &next).unwrap(), 2);
        assert_eq!(fs::read_to_string(copy.join("relative")).unwrap(), "local");
        assert!(copy.join("folder").is_symlink());
        assert_eq!(
            fs::read_to_string(external.join("keep")).unwrap(),
            "outside"
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
