use std::{collections::HashSet, ffi::OsStr, os::unix::ffi::OsStrExt};

use super::{
    super::{Item, Progress},
    *,
};

// Keep validated directory paths and deduplicate bind-mounted aliases by inode.
pub(crate) fn roots() -> io::Result<Vec<TrashRoot>> {
    let uid = effective_uid()?;
    let mounts = fs::read("/proc/self/mountinfo")?;
    let mut candidates = Vec::new();

    if let Some(data) = stilra_os::xdg::data_home() {
        candidates.push((data.join("Trash"), true));
    }

    let private = format!(".Trash-{uid}");
    let user = uid.to_string();

    for mount in stilra_os::mountinfo::parse(&mounts) {
        let shared = mount.point.join(".Trash");

        if shared_directory(&shared) {
            candidates.push((shared.join(&user), false));
        }

        candidates.push((mount.point.join(&private), false));
    }

    let mut seen = HashSet::new();

    Ok(candidates
        .into_iter()
        .filter_map(|(path, home)| {
            let metadata = path.symlink_metadata().ok()?;

            if !metadata.is_dir()
                || metadata.uid() != uid
                || !seen.insert((metadata.dev(), metadata.ino()))
            {
                return None;
            }

            Some(TrashRoot { path, uid, home })
        })
        .collect())
}

pub(crate) struct TrashRoot {
    path: PathBuf,
    uid: u32,
    home: bool,
}

pub(crate) fn contains(path: &Path) -> bool {
    stilra_os::xdg::data_home().is_some_and(|data| path.starts_with(data.join("Trash/files")))
        || path.ancestors().any(volume_files)
            && roots().is_ok_and(|roots| roots.iter().any(|root| path.starts_with(root.files())))
}

fn volume_files(path: &Path) -> bool {
    path.file_name() == Some(OsStr::new("files"))
        && path.parent().is_some_and(|root| {
            root.file_name()
                .is_some_and(|name| name.as_bytes().starts_with(b".Trash-"))
                || root.parent().and_then(Path::file_name) == Some(OsStr::new(".Trash"))
        })
}

impl TrashRoot {
    pub(crate) fn files(&self) -> PathBuf {
        self.path.join("files")
    }

    pub(crate) fn count(&self) -> usize {
        validate(&self.path, self.uid, self.home)
            .and_then(|()| self.entries("files"))
            .ok()
            .flatten()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .count()
    }

    fn entries(&self, name: &str) -> io::Result<Option<fs::ReadDir>> {
        let path = self.path.join(name);

        match validate(&path, self.uid, self.home).and_then(|()| fs::read_dir(path)) {
            Ok(entries) => Ok(Some(entries)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}

pub(in super::super) fn delete(path: &Path) -> io::Result<()> {
    if let Some(record) = record_of(path, true)? {
        remove_missing(stilra_os::file_tree::remove(path))?;
        return remove_record(&record);
    }

    stilra_os::file_tree::remove(path)
}

/// Moves a trashed item back to the location its `.trashinfo` records, then drops
/// the record. Never replaces an existing item; missing folders are recreated.
pub(in super::super) fn restore(path: &Path) -> io::Result<()> {
    let missing = |what: &str| io::Error::other(what.to_owned());
    let record = record_of(path, true)?.ok_or_else(|| missing("This item is not in Trash"))?;
    let text = fs::read_to_string(&record)?;
    let recorded = text
        .lines()
        .find_map(|line| line.strip_prefix("Path="))
        .and_then(stilra_os::file_uri::decode_field)
        .ok_or_else(|| missing("The original location is unknown"))?;
    let mut destination = PathBuf::from(recorded);

    if destination.is_relative() {
        // Volume Trash records are relative to the volume's top directory.
        let root = path.parent().and_then(Path::parent);
        let top = root.and_then(|root| {
            if root
                .file_name()
                .is_some_and(|name| name.as_bytes().starts_with(b".Trash-"))
            {
                root.parent()
            } else {
                root.parent().and_then(Path::parent)
            }
        });
        destination = top
            .ok_or_else(|| missing("The original location is unknown"))?
            .join(destination);
    }

    if let Some(directory) = destination.parent() {
        fs::create_dir_all(directory)?;
    }

    stilra_sys::rename::exclusive(path, &destination).map_err(|error| {
        if error.kind() == io::ErrorKind::AlreadyExists {
            io::Error::new(
                error.kind(),
                format!("{} already exists", destination.display()),
            )
        } else {
            error
        }
    })?;

    remove_record(&record)
}

/// After an elevated delete: drop the user-owned record of a trashed item.
pub(in super::super) fn forget(path: &Path) -> io::Result<()> {
    record_of(path, false)?.map_or(Ok(()), |record| remove_record(&record))
}

pub(in super::super) fn remove_record(record: &Path) -> io::Result<()> {
    let Err(error) = remove_missing(fs::remove_file(record)) else {
        return Ok(());
    };

    // An orphan payload may fit while its name plus ".trashinfo" does not.
    // ENAMETOOLONG can also mean the full path was too long, so confirm
    // the record is absent before treating this as a successful cleanup.
    if error.kind() == io::ErrorKind::InvalidFilename
        && let Some(parent) = record.parent()
    {
        for entry in fs::read_dir(parent)? {
            if entry?.path() == record {
                return Err(error);
            }
        }

        return Ok(());
    }

    Err(error)
}

// The `.trashinfo` record of a payload directly inside a Trash `files` folder.
fn record_of(path: &Path, strict: bool) -> io::Result<Option<PathBuf>> {
    let Some(parent) = path.parent() else {
        return Ok(None);
    };

    if !(volume_files(parent)
        || stilra_os::xdg::data_home().is_some_and(|data| parent == data.join("Trash/files")))
    {
        return Ok(None);
    }

    let Some(root) = roots()?.into_iter().find(|root| parent == root.files()) else {
        return Ok(None);
    };

    validate(&root.path, root.uid, root.home)?;
    validate(parent, root.uid, root.home)?;
    let info = root.path.join("info");
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".trashinfo");

    if strict {
        remove_missing(validate(&info, root.uid, root.home))?;
    }

    Ok(Some(info.join(name)))
}

pub(in super::super) fn pending(progress: &Progress) -> io::Result<Vec<Item>> {
    let mut items = Vec::new();

    for root in roots()? {
        progress.checkpoint()?;
        validate(&root.path, root.uid, root.home)
            .map_err(|error| io::Error::other(format!("{}: {error}", root.path.display())))?;
        let info = root.path.join("info");
        let records = root.entries("info")?;

        for entry in root.entries("files")?.into_iter().flatten() {
            progress.checkpoint()?;
            let entry = entry?;
            let mut record = entry.file_name();
            record.push(".trashinfo");
            items.push(Item {
                source: entry.path(),
                destination: records.as_ref().map(|_| info.join(record)),
                finishing_merge: false,
            });
        }

        for entry in records.into_iter().flatten() {
            progress.checkpoint()?;
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.as_bytes().strip_suffix(b".trashinfo") else {
                continue;
            };

            if name.is_empty() || matches!(name, b"." | b"..") {
                continue;
            }

            let payload = root.files().join(OsStr::from_bytes(name));

            if payload
                .symlink_metadata()
                .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
            {
                items.push(Item {
                    source: entry.path(),
                    destination: None,
                    finishing_merge: false,
                });
            }
        }
    }

    Ok(items)
}

pub(in super::super) fn empty_item(item: &Item) -> io::Result<()> {
    remove_missing(stilra_os::file_tree::remove(&item.source))?;

    if let Some(record) = &item.destination {
        remove_record(record)?;
    }

    Ok(())
}

fn remove_missing(result: io::Result<()>) -> io::Result<()> {
    result.or_else(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            Ok(())
        } else {
            Err(error)
        }
    })
}
