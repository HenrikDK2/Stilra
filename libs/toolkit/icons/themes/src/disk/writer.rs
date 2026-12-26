//! One ordered queue per open disk. The directory lock spans read, merge
//! and atomic publication, including across processes and resolver instances.
use super::{PACK_FILE, Pack, Record, pack, private_dir, write_private};
use std::{
    io,
    os::fd::AsRawFd,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
};

pub(super) struct Writer {
    sender: Option<mpsc::SyncSender<Vec<Record>>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Writer {
    pub(super) fn start(stamp: PathBuf) -> io::Result<Self> {
        let (sender, receiver) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("icon-cache".into())
            .spawn(move || {
                for batch in receiver {
                    publish(&stamp, batch);
                }
            })?;
        Ok(Self {
            sender: Some(sender),
            worker: Some(worker),
        })
    }
    pub(super) fn submit(&self, batch: Vec<Record>) -> Result<(), Vec<Record>> {
        self.sender
            .as_ref()
            .unwrap()
            .try_send(batch)
            .map_err(|error| match error {
                mpsc::TrySendError::Full(batch) | mpsc::TrySendError::Disconnected(batch) => batch,
            })
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        drop(self.sender.take());
        if self.worker.take().unwrap().join().is_err() {
            report(io::Error::other("icon cache worker panicked"));
        }
    }
}

pub(super) fn report(error: io::Error) {
    stilra_log::warn!(
        "icons",
        error = error.to_string(),
        "Could not update icon cache"
    );
}

pub(super) fn publish(stamp: &Path, entries: Vec<Record>) {
    if let Err(error) = merge(stamp, entries) {
        report(error);
    }
}

fn merge(stamp: &Path, entries: Vec<Record>) -> io::Result<()> {
    private_dir(stamp).ok_or(io::ErrorKind::PermissionDenied)?;
    let directory = stilra_sys::fs::open_directory(stamp)?;
    let info = directory.metadata()?;
    if info.uid() != stilra_sys::peercred::effective_uid() || info.mode() & 0o077 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }

    directory.lock()?;
    let pinned = PathBuf::from(format!("/proc/self/fd/{}", directory.as_raw_fd()));
    let mut merged = match Pack::open(&pinned.join(PACK_FILE)) {
        Some(pack) => pack.entries()?,
        None => Default::default(),
    };
    for (hash, bytes) in entries {
        if merged.len() >= pack::MAX_ENTRIES && !merged.contains_key(&hash) {
            continue;
        }
        merged.insert(hash, Arc::unwrap_or_clone(bytes));
    }

    let bytes = pack::encode(&merged).ok_or(io::ErrorKind::FileTooLarge)?;
    write_private(&pinned, PACK_FILE, &bytes)
}
