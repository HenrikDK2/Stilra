//! Conflict preview decoding and staged transfer helpers.

use std::{
    fs::Metadata,
    io::{self, Read},
    os::unix::fs::MetadataExt,
    path::Path,
    sync::atomic::AtomicBool,
};

use stilra_image_decode::Preview;
use stilra_os_files::file_tree::{self, CopyOptions, Stage};
use stilra_sys::rename::exclusive;

use super::checkpoint;
use crate::{direct, undo::Entry};

pub(super) fn preview(path: &Path, metadata: &Metadata) -> Option<Preview> {
    const LIMIT: u64 = 16 * 1024 * 1024;

    if !metadata.is_file() || metadata.len() > LIMIT {
        return None;
    }

    let mut file = stilra_sys::fs::open_regular(path).ok()?;
    let mut bytes = vec![0; 8];
    file.read_exact(&mut bytes).ok()?;

    if !bytes.starts_with(b"\xff\xd8") && bytes != b"\x89PNG\r\n\x1a\n" {
        return None;
    }

    file.take(LIMIT - 8).read_to_end(&mut bytes).ok()?;

    Preview::decode(&bytes, 56).ok()
}

pub(crate) fn move_path(
    source: &Path,
    destination: &Path,
    cancel: &AtomicBool,
    advance: &impl Fn(u64),
) -> io::Result<Entry> {
    checkpoint(cancel)?;

    let original = source.symlink_metadata()?;
    match exclusive(source, destination) {
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            direct::move_copy(source, destination, cancel, advance).map(Entry::from_moved)
        }
        result => result.map(|()| Entry::from_meta(&original)),
    }
}

pub(super) fn prepare(
    source: &Path,
    destination: &Path,
    cancel: &AtomicBool,
    advance: impl Fn(u64),
) -> io::Result<Stage> {
    let stage = Stage::beside(destination)?;
    let payload = stage.path().join("payload");
    let mut options = CopyOptions::default();

    if files_devices::removable(stage.path().metadata()?.dev()) {
        options = options.removable();
    }

    file_tree::copy(source, &payload, &options, &|bytes| {
        advance(bytes);
        checkpoint(cancel)
    })?;
    checkpoint(cancel)?;
    Ok(stage)
}
