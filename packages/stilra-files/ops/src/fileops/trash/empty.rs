use std::{
    collections::HashSet,
    ffi::OsStr,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
};

use super::{
    super::{Item, Progress},
    location::{shared_directory, validate},
    *,
};

// Keep validated directory paths and deduplicate bind-mounted aliases by inode.
pub(crate) fn roots() -> io::Result<Vec<TrashRoot>> {
    let uid = effective_uid()?;
    let mounts = fs::read("/proc/self/mountinfo")?;
    let mut candidates = Vec::new();

    if let Some(data) = stilra_os_api::xdg::data_home() {
        candidates.push((data.join("Trash"), true));
    }

    let private = format!(".Trash-{uid}");
    let user = uid.to_string();

    for mount in stilra_os_files::mountinfo::parse(&mounts) {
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

/// Whether `path` is a Trash `files` folder itself: the drop target a Trash entry stands for.
pub(crate) fn is_root(path: &Path) -> bool {
    stilra_os_api::xdg::data_home().is_some_and(|data| path == data.join("Trash/files"))
        || volume_files(path)
            && roots().is_ok_and(|roots| roots.iter().any(|root| root.files() == path))
}

pub(crate) fn contains(path: &Path) -> bool {
    stilra_os_api::xdg::data_home().is_some_and(|data| path.starts_with(data.join("Trash/files")))
        || path.ancestors().any(volume_files)
            && roots().is_ok_and(|roots| roots.iter().any(|root| path.starts_with(root.files())))
}

pub(super) fn volume_files(path: &Path) -> bool {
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
pub(super) fn record_of(path: &Path, strict: bool) -> io::Result<Option<PathBuf>> {
    let Some(parent) = path.parent() else {
        return Ok(None);
    };

    if !(volume_files(parent)
        || stilra_os_api::xdg::data_home().is_some_and(|data| parent == data.join("Trash/files")))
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
            items.push(removal(entry.path(), Some(info.join(record)), false)?);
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
                items.push(removal(entry.path(), Some(payload), true)?);
            }
        }
    }

    Ok(items)
}

/// The selected entry and its optional sibling record or missing payload.
/// A missing peer must remain missing until the orphan is removed.
pub(in super::super) struct Removal {
    source: Stamp,
    peer: Option<Stamp>,
}

fn stamp(path: &Path) -> io::Result<Option<Stamp>> {
    match path.symlink_metadata() {
        Ok(meta) => Ok(Some(Stamp::from(&meta))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error)
            if error.kind() == io::ErrorKind::InvalidFilename
                && path
                    .file_name()
                    .is_some_and(|name| name.as_bytes().len() > 255) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

fn removal(source: PathBuf, destination: Option<PathBuf>, orphan_record: bool) -> io::Result<Item> {
    let source_stamp = Stamp::from(&source.symlink_metadata()?);
    let peer = destination.as_deref().map(stamp).transpose()?.flatten();
    if orphan_record && peer.is_some() {
        return Err(changed());
    }
    Ok(Item {
        removal: Some(Box::new(Removal {
            source: source_stamp,
            peer,
        })),
        ..Item::new(source, destination)
    })
}

fn changed() -> io::Error {
    io::Error::other("Item changed before permanent deletion")
}

impl super::super::Job {
    /// Prepare on a loader lane before presenting the confirmation.
    pub fn prepare_delete(paths: Vec<PathBuf>) -> io::Result<Self> {
        let mut job = Self::new(super::super::Kind::Delete, Vec::new(), None);
        for path in paths {
            let record = record_of(&path, true)?;
            job.pending.push_back(removal(path, record, false)?);
        }
        job.total = job.pending.len();
        Ok(job)
    }
}

impl Item {
    pub(in super::super) fn verify_removal(&self) -> io::Result<()> {
        let expected = self.removal.as_ref().ok_or_else(changed)?;
        if stamp(&self.source)? != Some(expected.source) {
            return Err(changed());
        }
        self.verify_peer(expected)
    }

    fn verify_peer(&self, expected: &Removal) -> io::Result<()> {
        if self
            .destination
            .as_deref()
            .map(stamp)
            .transpose()?
            .flatten()
            != expected.peer
        {
            return Err(changed());
        }
        Ok(())
    }

    pub(in super::super) fn forget_record(&self) -> io::Result<()> {
        let expected = self.removal.as_ref().ok_or_else(changed)?;
        if let Some(record) = self.destination.as_deref()
            && expected.peer.is_some()
        {
            self.verify_peer(expected)?;
            remove_record(record)?;
        }
        Ok(())
    }
}

pub(in super::super) fn empty_item(item: &Item) -> io::Result<()> {
    item.verify_removal()?;

    // Trash holds only what its owner deleted. Elsewhere a read-only folder still
    // protects its contents.
    if item.destination.is_some() {
        stilra_os_files::file_tree::remove_protected(&item.source)?;
    } else {
        stilra_os_files::file_tree::remove(&item.source)?;
    }

    item.forget_record()
}

#[cfg(test)]
mod tests;

fn remove_missing(result: io::Result<()>) -> io::Result<()> {
    result.or_else(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            Ok(())
        } else {
            Err(error)
        }
    })
}
