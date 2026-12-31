use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

use stilra_os_files::mountinfo::Mount;

use super::super::batch_cache::BatchCache;

/// Where an item goes in Trash and which path its record keeps.
pub struct TrashLocation {
    /// Trash directory that receives the item.
    pub root: PathBuf,
    /// Path written to the record, relative to the mount for a volume Trash.
    pub original: PathBuf,
    /// Whether `root` is the home Trash.
    pub home: bool,
}

pub fn location(source: &Path, uid: u32) -> io::Result<TrashLocation> {
    let mut cache = BatchCache::default();
    location_cached(source, uid, &mut cache)
}

pub fn location_cached(
    source: &Path,
    uid: u32,
    cache: &mut BatchCache,
) -> io::Result<TrashLocation> {
    let data = stilra_os_api::xdg::data_home()
        .ok_or_else(|| io::Error::other("Trash location unavailable"))?;
    fs::create_dir_all(&data)?;

    let same_device = source.symlink_metadata()?.dev() == data.metadata()?.dev();
    let data_real = cache.canonicalize_dir(&data)?;
    // Restore never follows links, so record where the item really was.
    let absolute = cache.canonicalize_parent(source)?;
    let mounts = match cache.mounts() {
        Err(_) if same_device => {
            return Ok(TrashLocation {
                root: data.join("Trash"),
                original: absolute,
                home: true,
            });
        }
        mounts => mounts?,
    };
    let mount = deepest(mounts, &absolute);

    // Bind mounts share a device number, but a rename never crosses mounts.
    if same_device
        && mount.map(|mount| &mount.point) == deepest(mounts, &data_real).map(|mount| &mount.point)
    {
        return Ok(TrashLocation {
            root: data.join("Trash"),
            original: absolute,
            home: true,
        });
    }

    let mount = mount.ok_or_else(|| io::Error::other("Cannot find the mount for this item"))?;
    let original = absolute
        .strip_prefix(&mount.point)
        .map_err(|_| io::Error::other("Mount point does not contain item path"))?;
    if original.as_os_str().is_empty() {
        return Err(io::Error::other("Cannot move a mount point to Trash"));
    }

    let shared = mount.point.join(".Trash");
    let fallback = mount.point.join(format!(".Trash-{uid}"));

    let root = if shared_directory(&shared) {
        let private = shared.join(uid.to_string());

        if trash_directory(&private, uid, false).is_ok() {
            private
        } else {
            fallback
        }
    } else {
        fallback
    };

    Ok(TrashLocation {
        root,
        original: original.to_owned(),
        home: false,
    })
}

/// The mount that holds `path`: the last one listed among the longest matches is on top.
fn deepest<'a>(mounts: &'a [Mount], path: &Path) -> Option<&'a Mount> {
    mounts
        .iter()
        .filter(|mount| path.starts_with(&mount.point))
        .max_by_key(|mount| mount.point.components().count())
}

pub fn shared_directory(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|metadata| metadata.is_dir() && metadata.mode() & 0o1000 != 0)
}

pub fn trash_directory(path: &Path, uid: u32, home: bool) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => validate(path, uid, home),
        Err(error) => Err(error),
    }
}

pub fn validate(path: &Path, uid: u32, home: bool) -> io::Result<()> {
    let metadata = path.symlink_metadata()?;
    // Existing home trashes may have been created with the desktop's umask.
    let forbidden = if home { 0o022 } else { 0o077 };

    if metadata.is_dir() && metadata.uid() == uid && metadata.mode() & forbidden == 0 {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "The Trash folder has an unsafe owner or mode: \
             it must belong to you and not be writable by others",
        ))
    }
}

pub fn effective_uid() -> io::Result<u32> {
    fs::read_to_string("/proc/self/status")?
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .and_then(|fields| fields.split_whitespace().nth(1))
        .and_then(|uid| uid.parse().ok())
        .ok_or_else(|| io::Error::other("Cannot read effective user ID"))
}

pub fn write_record(path: &Path, contents: &str) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path)?;
    let result = file
        .write_all(contents.as_bytes())
        .and_then(|()| file.sync_all());
    if result.is_err()
        && let Err(err) = fs::remove_file(path)
        && err.kind() != io::ErrorKind::NotFound
    {
        stilra_log::debug!(
            "files-ops",
            error = err,
            "failed removing incomplete trashinfo record"
        );
    }

    result
}
