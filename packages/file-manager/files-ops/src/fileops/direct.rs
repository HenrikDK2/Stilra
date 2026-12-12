//! FUSE-safe direct copy and move without hidden staging or `renameat2`.

use std::{
    fs::{self, File, FileTimes, Metadata, OpenOptions},
    io::{self, Read},
    os::unix::fs::symlink,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

use stilra_os::file_tree;

use super::{
    Kind, Progress,
    transfer::checkpoint,
    undo::{Change, Copied},
};

const CHUNK_BYTES: u64 = 1024 * 1024;
const EINVAL: i32 = 22;
const ENOSYS: i32 = 38;
const EOPNOTSUPP: i32 = 95;

pub(super) fn is_virtual(source: &Path, destination: &Path) -> bool {
    crate::devices::is_virtual_fs(source) || crate::devices::is_virtual_fs(destination)
}

pub(super) fn publish(
    kind: Kind,
    source: &Path,
    destination: &Path,
    progress: &Progress,
) -> io::Result<Vec<Change>> {
    let advance = |bytes| {
        progress.bytes.fetch_add(bytes, Ordering::Relaxed);
    };

    match kind {
        Kind::Copy => {
            copy_tree(source, destination, false, &progress.cancel, &advance)?;
            Ok(vec![Change::Copy(Copied::new(destination, destination)?)])
        }
        Kind::Move | Kind::Rename => {
            move_path(source, destination, false, &progress.cancel, &advance)?;
            Ok(vec![Change::Move(source.into(), destination.into())])
        }
        Kind::Extract => {
            copy_tree(source, destination, false, &progress.cancel, &|_| {})?;
            let copied = Copied::new(destination, destination)?;
            file_tree::remove(source)?;
            Ok(vec![Change::Copy(copied)])
        }
        _ => unreachable!(),
    }
}

pub(super) fn replace(
    kind: Kind,
    source: &Path,
    destination: &Path,
    progress: &Progress,
) -> io::Result<Vec<Change>> {
    let advance = |bytes| {
        progress.bytes.fetch_add(bytes, Ordering::Relaxed);
    };

    match kind {
        Kind::Copy => {
            copy_tree(source, destination, true, &progress.cancel, &advance)?;
            Ok(vec![Change::Copy(Copied::new(destination, destination)?)])
        }
        Kind::Move | Kind::Rename => {
            move_path(source, destination, true, &progress.cancel, &advance)?;
            Ok(vec![Change::Move(source.into(), destination.into())])
        }
        _ => unreachable!(),
    }
}

pub(super) fn move_path(
    source: &Path,
    destination: &Path,
    replace: bool,
    cancel: &AtomicBool,
    advance: &impl Fn(u64),
) -> io::Result<()> {
    checkpoint(cancel)?;

    if !replace && file_tree::entry_exists(destination)? {
        return Err(io::Error::from(io::ErrorKind::AlreadyExists));
    }

    if replace && file_tree::entry_exists(destination)? {
        file_tree::remove(destination)?;
    }

    match fs::rename(source, destination) {
        Ok(()) => Ok(()),
        Err(error) if is_cross_or_unsupported(&error) => {
            copy_tree(source, destination, false, cancel, advance)?;
            file_tree::remove(source)
        }
        Err(error) => Err(error),
    }
}

fn copy_tree(
    source: &Path,
    destination: &Path,
    replace: bool,
    cancel: &AtomicBool,
    advance: &impl Fn(u64),
) -> io::Result<()> {
    checkpoint(cancel)?;
    let metadata = fs::symlink_metadata(source)?;
    let kind = metadata.file_type();

    if kind.is_symlink() {
        if replace && file_tree::entry_exists(destination)? {
            file_tree::remove(destination)?;
        }

        return symlink(fs::read_link(source)?, destination);
    }

    if kind.is_dir() {
        if replace && file_tree::entry_exists(destination)? {
            file_tree::remove(destination)?;
        }

        fs::create_dir(destination)?;

        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_tree(
                &entry.path(),
                &destination.join(entry.file_name()),
                false,
                cancel,
                advance,
            )?;
        }

        if let Ok(output) = File::open(destination) {
            apply_metadata(&output, &metadata)?;
        }

        return Ok(());
    }

    if kind.is_file() {
        return copy_file(source, destination, &metadata, replace, cancel, advance);
    }

    Err(io::Error::new(io::ErrorKind::Unsupported, "Special file"))
}

fn copy_file(
    source: &Path,
    destination: &Path,
    metadata: &Metadata,
    replace: bool,
    cancel: &AtomicBool,
    advance: &impl Fn(u64),
) -> io::Result<()> {
    if replace && file_tree::entry_exists(destination)? {
        file_tree::remove(destination)?;
    }

    let mut input = File::open(source)?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)?;

    let result = stream_file(&mut input, &mut output, cancel, advance);

    if result.is_err() {
        drop(output);
        let _ = fs::remove_file(destination);
        return result;
    }

    apply_metadata(&output, metadata)?;
    ignore_unsupported(output.sync_all())
}

fn stream_file(
    input: &mut File,
    output: &mut File,
    cancel: &AtomicBool,
    advance: &impl Fn(u64),
) -> io::Result<()> {
    loop {
        checkpoint(cancel)?;
        let copied = io::copy(&mut input.take(CHUNK_BYTES), output)?;
        advance(copied);

        if copied == 0 {
            return checkpoint(cancel);
        }
    }
}

fn apply_metadata(output: &File, metadata: &Metadata) -> io::Result<()> {
    if let (Ok(accessed), Ok(modified)) = (metadata.accessed(), metadata.modified()) {
        let times = FileTimes::new()
            .set_accessed(accessed)
            .set_modified(modified);
        ignore_unsupported(output.set_times(times))?;
    }

    ignore_unsupported(output.set_permissions(metadata.permissions()))
}

fn ignore_unsupported(result: io::Result<()>) -> io::Result<()> {
    match result {
        Ok(()) => Ok(()),
        Err(error) if is_unsupported(&error) => Ok(()),
        Err(error) => Err(error),
    }
}

fn is_unsupported(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput
    ) || matches!(error.raw_os_error(), Some(EINVAL | ENOSYS | EOPNOTSUPP))
}

fn is_cross_or_unsupported(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::CrossesDevices || is_unsupported(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;
    use stilra_os::file_tree::Stage;

    #[test]
    fn copy_direct_respects_replace_and_skips_staging() {
        let stage = Stage::with_prefix(Path::new("/tmp"), ".direct-copy-").unwrap();
        let src = stage.path().join("src.txt");
        let dst = stage.path().join("dst.txt");
        fs::write(&src, b"hello phone").unwrap();

        let cancel = AtomicBool::new(false);
        let bytes = AtomicU64::new(0);
        copy_tree(&src, &dst, false, &cancel, &|n| {
            bytes.fetch_add(n, Ordering::Relaxed);
        })
        .unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"hello phone");
        assert_eq!(bytes.load(Ordering::Relaxed), 11);

        let err = copy_tree(&src, &dst, false, &cancel, &|_| {}).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);

        fs::write(&src, b"updated").unwrap();
        copy_tree(&src, &dst, true, &cancel, &|_| {}).unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"updated");
    }

    #[test]
    fn move_direct_handles_conflicts_and_cleanup() {
        let stage = Stage::with_prefix(Path::new("/tmp"), ".direct-move-").unwrap();
        let src = stage.path().join("src.txt");
        let dst = stage.path().join("dst.txt");
        fs::write(&src, b"from-phone").unwrap();
        fs::write(&dst, b"existing").unwrap();

        let cancel = AtomicBool::new(false);
        let err = move_path(&src, &dst, false, &cancel, &|_| {}).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);

        move_path(&src, &dst, true, &cancel, &|_| {}).unwrap();
        assert!(!src.exists());
        assert_eq!(fs::read(&dst).unwrap(), b"from-phone");
    }

    #[test]
    fn cancelled_copy_cleans_partial_destination() {
        let stage = Stage::with_prefix(Path::new("/tmp"), ".direct-cancel-").unwrap();
        let src = stage.path().join("src.bin");
        let dst = stage.path().join("dst.bin");
        fs::write(&src, vec![7u8; 4096]).unwrap();

        let cancel = AtomicBool::new(true);
        let err = copy_tree(&src, &dst, false, &cancel, &|_| {}).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        assert!(!dst.exists());
    }

    #[test]
    fn ignore_unsupported_handles_fuse_errnos() {
        for errno in [EINVAL, ENOSYS, EOPNOTSUPP] {
            let err = io::Error::from_raw_os_error(errno);
            assert!(ignore_unsupported(Err(err)).is_ok());
        }

        let perm = io::Error::from(io::ErrorKind::PermissionDenied);
        assert!(ignore_unsupported(Err(perm)).is_err());
    }
}
