//! Where a screenshot goes: `<pictures>/Screenshots/Screenshot from <local date> <local time>.png`.
//!
//! Generic naming and URI code, candidates for extraction into a shared crate.
use stilra_image::{Image, Level, Png};
use stilra_os::AtomicWrite;
use stilra_time::LocalTime;

use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};

const SUBDIRECTORY: &str = "Screenshots";

/// The folder screenshots are written to.
pub(super) fn folder() -> io::Result<PathBuf> {
    stilra_os::xdg::pictures_dir()
        .map(|pictures| pictures.join(SUBDIRECTORY))
        .ok_or_else(|| io::Error::other("no home directory"))
}

/// The PNG file content of `image`.
pub(super) fn encode(image: &Image) -> io::Result<Vec<u8>> {
    Png::with_level(Level::Fast)
        .write(image)
        .map_err(io::Error::other)
}

/// Writes the PNG `bytes` as a new file in `folder`.
pub(super) fn write(bytes: &[u8], folder: &Path) -> io::Result<PathBuf> {
    let stem = format!("Screenshot from {}", LocalTime::now().file_stamp());
    let mut path = folder.join(format!("{stem}.png"));
    AtomicWrite::private(&path).without_sync().publish(
        |file| file.write_all(bytes),
        |temporary, _| {
            for number in 2.. {
                match stilra_sys::rename::exclusive(temporary, &path) {
                    Ok(()) => return Ok(()),
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                        path = folder.join(format!("{stem} ({number}).png"));
                    }
                    Err(error) => return Err(error),
                }
            }

            unreachable!()
        },
    )?;

    Ok(path)
}

/// `file://` URI of `path`, percent-encoding everything but unreserved
/// characters and `/`.
pub(super) fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");

    for byte in path.as_os_str().as_encoded_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                uri.push(*byte as char);
            }
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }

    uri
}
