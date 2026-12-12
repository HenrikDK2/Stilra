use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

use super::transfer::checkpoint;

mod empty;
pub(crate) use empty::{contains, roots};
pub(super) use empty::{delete, empty_item, forget, pending, remove_record};

pub(super) struct Stored {
    source: PathBuf,
    destination: PathBuf,
    record: PathBuf,
    contents: String,
}

impl Stored {
    pub fn apply(&self, forward: bool) -> io::Result<()> {
        use stilra_sys::rename::exclusive;

        if forward {
            write_record(&self.record, &self.contents)?;

            if let Err(error) = exclusive(&self.source, &self.destination) {
                fs::remove_file(&self.record)?;
                return Err(error);
            }
        } else {
            exclusive(&self.destination, &self.source)?;

            if let Err(error) = fs::remove_file(&self.record)
                && error.kind() != io::ErrorKind::NotFound
            {
                exclusive(&self.source, &self.destination)?;
                return Err(error);
            }
        }

        Ok(())
    }
}

/// Structured error returned when trashing a path on a virtual/FUSE filesystem.
#[derive(Debug)]
pub struct TrashUnsupported;

impl std::fmt::Display for TrashUnsupported {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Trash is not supported on this device; delete permanently instead")
    }
}

impl std::error::Error for TrashUnsupported {}

pub(super) fn put(source: &Path, cancel: &AtomicBool) -> io::Result<Stored> {
    put_with(source, cancel, crate::devices::is_virtual_fs)
}

fn put_with(
    source: &Path,
    cancel: &AtomicBool,
    is_virtual: impl FnOnce(&Path) -> bool,
) -> io::Result<Stored> {
    checkpoint(cancel)?;

    if is_virtual(source) {
        return Err(io::Error::new(io::ErrorKind::Unsupported, TrashUnsupported));
    }

    let uid = effective_uid()?;
    let (root, original, home) = location(source, uid)?;
    let files = root.join("files");
    let info = root.join("info");

    if source.starts_with(&root) || root.starts_with(source) {
        return Err(io::Error::other("Cannot move this item to Trash"));
    }

    for directory in [&root, &files, &info] {
        trash_directory(directory, uid, home)?;
    }

    if source.symlink_metadata()?.is_dir()
        && files.canonicalize()?.starts_with(source.canonicalize()?)
    {
        return Err(io::Error::other("Cannot move this folder to Trash"));
    }

    let name = source
        .file_name()
        .ok_or_else(|| io::Error::other("Missing file name"))?;
    let time = stilra_time::LocalTime::now();
    let date = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        time.date.year, time.date.month, time.date.day, time.hour, time.minute, time.second
    );
    let contents = files_core::trash_info(&original, &date);

    let name = if name.len() > 230 {
        std::ffi::OsString::from(stilra_os::random::hex(12)?)
    } else {
        name.to_owned()
    };

    for candidate in files_core::conflict_names(&files.join(name)) {
        let mut record = candidate.file_name().unwrap_or_default().to_owned();
        record.push(".trashinfo");
        let record = info.join(record);

        match write_record(&record, &contents) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }

        match stilra_sys::rename::exclusive(source, &candidate) {
            Ok(()) => {
                return Ok(Stored {
                    source: source.into(),
                    destination: candidate,
                    record,
                    contents,
                });
            }
            Err(error) => {
                fs::remove_file(record)?;

                if error.kind() != io::ErrorKind::AlreadyExists {
                    return Err(error);
                }
            }
        }
    }

    Err(io::Error::other("No available Trash name"))
}

fn location(source: &Path, uid: u32) -> io::Result<(PathBuf, PathBuf, bool)> {
    let data = stilra_os::xdg::data_home()
        .ok_or_else(|| io::Error::other("Trash location unavailable"))?;
    fs::create_dir_all(&data)?;

    let metadata = source.symlink_metadata()?;

    if metadata.dev() == data.metadata()?.dev() {
        return Ok((data.join("Trash"), source.to_owned(), true));
    }

    let absolute = source
        .parent()
        .and_then(|parent| source.file_name().map(|name| (parent, name)))
        .ok_or_else(|| io::Error::other("Missing file name"))?;
    let absolute = absolute.0.canonicalize()?.join(absolute.1);
    let mounts = fs::read("/proc/self/mountinfo")?;
    let mount = stilra_os::mountinfo::parse(&mounts)
        .filter(|mount| absolute.starts_with(&mount.point))
        .max_by_key(|mount| mount.point.components().count())
        .ok_or_else(|| io::Error::other("Cannot find the mount for this item"))?;
    let original = absolute
        .strip_prefix(&mount.point)
        .expect("mount contains path");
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

    Ok((root, original.to_owned(), false))
}

fn shared_directory(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|metadata| metadata.is_dir() && metadata.mode() & 0o1000 != 0)
}

fn trash_directory(path: &Path, uid: u32, home: bool) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => validate(path, uid, home),
        Err(error) => Err(error),
    }
}

fn validate(path: &Path, uid: u32, home: bool) -> io::Result<()> {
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

fn effective_uid() -> io::Result<u32> {
    fs::read_to_string("/proc/self/status")?
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .and_then(|fields| fields.split_whitespace().nth(1))
        .and_then(|uid| uid.parse().ok())
        .ok_or_else(|| io::Error::other("Cannot read effective user ID"))
}

fn write_record(path: &Path, contents: &str) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path)?;
    let result = file
        .write_all(contents.as_bytes())
        .and_then(|()| file.sync_all());
    if result.is_err() {
        let _ = fs::remove_file(path);
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trash_unsupported_error_formats_and_downcasts() {
        let error = io::Error::new(io::ErrorKind::Unsupported, TrashUnsupported);
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
        assert!(
            error
                .get_ref()
                .is_some_and(|inner| inner.is::<TrashUnsupported>())
        );
        assert!(error.to_string().contains("delete permanently"));
    }

    #[test]
    fn virtual_fs_path_is_rejected_before_exdev() {
        let virtual_path = Path::new("/run/user/1000/gvfs/mtp:host=Phone/DCIM/photo.jpg");
        let cancel = AtomicBool::new(false);
        let error = put_with(virtual_path, &cancel, |path| path == virtual_path)
            .err()
            .expect("virtual path must fail");
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
        assert!(
            error
                .get_ref()
                .is_some_and(|inner| inner.is::<TrashUnsupported>())
        );
    }

    #[test]
    fn cancelled_trash_does_not_probe_virtual_filesystem() {
        let cancel = AtomicBool::new(true);
        let error = put_with(Path::new("/unused"), &cancel, |_| {
            panic!("cancelled Trash must not probe the filesystem")
        })
        .err()
        .expect("cancelled Trash must fail");
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    }
}
