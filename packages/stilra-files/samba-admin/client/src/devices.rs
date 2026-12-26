//! Serialize writes to device permissions.
use std::{
    fs::{File, OpenOptions},
    io,
    os::unix::fs::OpenOptionsExt,
    path::Path,
};
pub use stilra_samba_admin_api::devices::*;

/// Waits for the lock every change of [`PINS`] and [`WAITING`] holds; it ends with the file.
pub fn lock() -> io::Result<File> {
    let lock = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(Path::new(PINS).with_file_name("lock"))?;
    lock.lock()?;

    Ok(lock)
}
