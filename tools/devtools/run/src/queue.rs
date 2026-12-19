//! A machine-wide queue for full gates: at most `SLOTS` run at once.
//!
//! A slot is an `flock` on a file under `$XDG_RUNTIME_DIR` (else `/tmp`). The kernel drops the
//! lock when the process dies, however it dies, so a killed holder frees its slot.

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// How many full gates may run at once on this machine.
const SLOTS: usize = 2;

/// Most waiters whose place is counted; later ones are all reported at this place.
const PLACES: usize = 64;

fn dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map_or_else(|| PathBuf::from("/tmp"), PathBuf::from)
}

fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
}

/// An exclusive lock on `path`: at once with `wait` false (`None` when taken), else when free.
fn lock(path: &Path, wait: bool) -> io::Result<Option<File>> {
    let file = open(path)?;
    if wait {
        file.lock()?;
        Ok(Some(file))
    } else {
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }
}

/// Take a free slot, if any.
fn free_slot(dir: &Path) -> io::Result<Option<File>> {
    for slot in 0..SLOTS {
        if let Some(file) = lock(&dir.join(format!("stilra-gate-slot-{slot}.lock")), false)? {
            return Ok(Some(file));
        }
    }
    Ok(None)
}

/// Block until any slot frees: one thread waits on each, and the first to get its lock wins.
/// A thread that gets one later drops it with the channel.
fn wait_for_slot(dir: &Path) -> io::Result<File> {
    let (send, receive) = mpsc::channel();
    for slot in 0..SLOTS {
        let path = dir.join(format!("stilra-gate-slot-{slot}.lock"));
        let send = send.clone();
        std::thread::spawn(move || {
            // A failed send means a slot was taken already; the lock then drops here.
            send.send(lock(&path, true)).ok();
        });
    }
    drop(send);
    match receive.recv() {
        Ok(Ok(Some(file))) => Ok(file),
        Ok(Ok(None)) => Err(io::Error::other("a blocking lock did not block")),
        Ok(Err(error)) => Err(error),
        Err(error) => Err(io::Error::other(error)),
    }
}

/// Mark this process as waiting; the number of waiters ahead of it, plus one, is its place.
fn take_place(dir: &Path) -> io::Result<(usize, Option<File>)> {
    for place in 0..PLACES {
        if let Some(file) = lock(&dir.join(format!("stilra-gate-wait-{place}.lock")), false)? {
            return Ok((place + 1, Some(file)));
        }
    }
    Ok((PLACES, None))
}

/// Hold a slot until dropped. Returns at once when one is free, else prints the place once and
/// blocks (no polling).
pub fn acquire() -> io::Result<File> {
    let dir = dir();
    if let Some(file) = free_slot(&dir)? {
        return Ok(file);
    }
    let (place, waiting) = take_place(&dir)?;
    eprintln!("gate queued: place {place}; {SLOTS} gates are running");
    let slot = wait_for_slot(&dir)?;
    drop(waiting);
    Ok(slot)
}
