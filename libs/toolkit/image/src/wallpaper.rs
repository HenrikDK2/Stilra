//! Per-output blurred previews for the lock screen. Only the wallpaper client
//! supplies pixels, after placement and compositing over its own solid colour.

use crate::{BackdropBlur, Image, Mode};
use std::{
    fs::{self, File, TryLockError},
    io::{Read, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};
use stilra_os_api::{AtomicWrite, xdg};
use stilra_sys::{
    fs::{open_directory, open_regular},
    peercred::effective_uid,
};

/// Enough for an 8K wallpaper downsampled eightfold on each axis.
const LIMIT: u64 = 4 * 1024 * 1024;
const MAX_EDGE: usize = 2048;

fn permitted(width: usize, height: usize) -> bool {
    width.max(height) <= MAX_EDGE && width * height * 3 + 32 <= LIMIT as usize
}

fn location(compositor: u32, output: u32) -> Option<PathBuf> {
    let runtime = xdg::runtime_dir()?;
    let directory = runtime.symlink_metadata().ok()?;

    if !runtime.is_absolute()
        || !directory.is_dir()
        || directory.uid() != effective_uid()
        || directory.mode() & 0o077 != 0
    {
        return None;
    }

    // A registry name is unique only within its compositor.
    Some(output_path(&runtime, compositor, output))
}

fn output_path(runtime: &Path, compositor: u32, output: u32) -> PathBuf {
    runtime
        .join(format!("stilra-wallpaper-{compositor}-{output}"))
        .join("current")
}

/// Staged by the image worker. A prefetched slide must remain invisible
/// until the wallpaper surface commits the completed transition.
pub struct Preview {
    path: PathBuf,
    bytes: Vec<u8>,
}

impl Preview {
    pub fn prepare(compositor: u32, output: u32, image: &Image) -> Option<Self> {
        let path = location(compositor, output)?;
        let blurred = BackdropBlur::default()
            .prepare(image, (image.width, image.height), Mode::Stretch)
            .ok()?;
        if !permitted(blurred.width, blurred.height) {
            return None;
        }
        let mut bytes = format!("P6\n{} {}\n255\n", blurred.width, blurred.height).into_bytes();
        bytes.reserve(blurred.pixels.len() * 3);
        for pixel in blurred.pixels {
            bytes.extend_from_slice(&pixel.to_be_bytes()[1..]);
        }

        Some(Self { path, bytes })
    }

    /// Keep the returned guard for exactly the lifetime of this slide.
    pub fn present(self) -> Option<Presented> {
        fs::create_dir_all(self.path.parent()?).ok()?;
        let _directory = publishing(&self.path)?;
        let mut owner = None;
        AtomicWrite::private(&self.path)
            .without_sync()
            .write_with(|file| {
                file.try_lock()?;
                owner = Some(file.try_clone()?);
                file.write_all(&self.bytes)
            })
            .ok()?;
        Some(Presented {
            file: owner?,
            path: self.path,
        })
    }
}

/// Serialize replacement and removal for this output only. Explicitly
/// unlock since a concurrent fork can retain an open file description
/// until exec, even for descriptors marked close-on-exec.
struct Publication(File);

impl Drop for Publication {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

fn publishing(path: &Path) -> Option<Publication> {
    let directory = open_directory(path.parent()?).ok()?;
    directory.try_lock().ok()?;
    Some(Publication(directory))
}

/// Holds the advisory lock on one published inode. A new slide may have
/// already replaced this file when an old screen is reset or disconnected.
pub struct Presented {
    path: PathBuf,
    file: File,
}

impl Drop for Presented {
    fn drop(&mut self) {
        let _ = self.file.unlock();
        if let Some(_directory) = publishing(&self.path)
            && let Ok(owner) = self.file.metadata()
            && let Ok(named) = self.path.symlink_metadata()
            && (owner.dev(), owner.ino()) == (named.dev(), named.ino())
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Read the last fully presented wallpaper, ignoring stale files even after
/// an unclean exit. Never wait for another process on the lock's paint path.
pub fn current(compositor: u32, output: u32) -> Option<Image> {
    read(&location(compositor, output)?)
}

/// The folder that [`current`]'s file for `output` appears in, made for a reader that wants to
/// watch it before the wallpaper client drew there.
pub fn folder(compositor: u32, output: u32) -> Option<PathBuf> {
    let folder = location(compositor, output)?.parent()?.to_owned();
    fs::create_dir_all(&folder).ok()?;

    Some(folder)
}

fn read(path: &Path) -> Option<Image> {
    let _directory = open_directory(path.parent()?).ok()?;
    let file = open_regular(path).ok()?;
    let meta = file.metadata().ok()?;
    if meta.uid() != effective_uid()
        || meta.mode() & 0o077 != 0
        || meta.len() > LIMIT
        || !matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock))
    {
        return None;
    }

    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 != meta.len() || !bytes.starts_with(b"P6\n") {
        return None;
    }

    let (width, height) = crate::pnm::size(&bytes).ok()?;
    if !permitted(width, height) {
        return None;
    }
    crate::pnm::decode(&bytes).ok()
}

pub use crate::playlist::has_image_extension;

/// Limit work on the lock's synchronous fallback path before decoding a
/// configured still. Live previews never refer the reader to a source path.
pub fn still(path: &Path) -> Option<Image> {
    still_for(path, None)
}

/// [`still`] for an output of `fit` pixels: a JPEG much larger than the output decodes at a
/// reduced scale that still covers `fit` in either orientation.
pub fn still_for(path: &Path, fit: Option<(usize, usize)>) -> Option<Image> {
    const MAX_BYTES: u64 = 64 * 1024 * 1024;
    let file = open_regular(&path.canonicalize().ok()?).ok()?;
    if file.metadata().ok()?.len() > MAX_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    let webp = if crate::webp::matches(&bytes) {
        Some(crate::webp::Frame::parse(&bytes).ok()?)
    } else {
        None
    };
    let (width, height) = match &webp {
        Some(frame) => frame.size,
        None => crate::source_size(&bytes).ok()?,
    };
    if bytes.len() as u64 > MAX_BYTES
        || width.max(height) > 16384
        || width * height > 32 * 1024 * 1024
    {
        return None;
    }
    match webp {
        Some(frame) => frame.decode().ok(),
        None => match fit {
            Some(fit) if bytes.starts_with(crate::JPEG_SOI) => {
                let ratio = width.min(height) / fit.0.max(fit.1).max(1);
                let scale = crate::JpegScale::for_ratio(ratio);
                crate::decode_jpeg(&bytes, scale, 1).ok()
            }
            _ => crate::decode(&bytes).ok(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::fs::{PermissionsExt, symlink},
        process::Command,
    };
    use stilra_test::Sandbox;

    fn slide(path: &Path, red: u8) -> Preview {
        let mut bytes = b"P6\n1 1\n255\n".to_vec();
        bytes.extend([red, 0, 0]);
        Preview {
            path: path.into(),
            bytes,
        }
    }

    #[test]
    fn slide_lifetime_is_independent_of_prefetch_and_other_outputs() {
        let home = Sandbox::new("wallpaper-present");
        let primary = home.join("primary");
        let secondary = home.join("secondary");
        let second = slide(&secondary, 64).present().unwrap();
        let old = slide(&primary, 255).present().unwrap();
        let next = slide(&primary, 128);
        assert_eq!(read(&primary).unwrap().pixels, [0xffff0000]);
        let current = next.present().unwrap();
        drop(old);
        assert_eq!(read(&primary).unwrap().pixels, [0xff800000]);
        drop(current);
        assert!(!primary.exists());
        assert_eq!(read(&secondary).unwrap().pixels, [0xff400000]);
        drop(second);
        assert!(!secondary.exists());
    }

    #[test]
    fn a_busy_publisher_does_not_block_another_output() {
        let home = Sandbox::new("wallpaper-outputs");
        let primary = output_path(home.path(), 42, 1);
        let secondary = output_path(home.path(), 42, 2);
        let _first = slide(&primary, 255).present().unwrap();
        let _busy = publishing(&primary).unwrap();
        let other = slide(&secondary, 64)
            .present()
            .expect("independent publication");
        assert_eq!(read(&secondary).unwrap().pixels, [0xff400000]);
        drop(other);
        assert!(!secondary.exists());
    }

    #[test]
    fn inherited_descriptors_do_not_extend_preview_lifetimes() {
        let home = Sandbox::new("wallpaper-fork");
        let path = home.join("display");
        let shown = slide(&path, 255).present().unwrap();
        let reader = open_regular(&path).unwrap();
        let _inherited = shown.file.try_clone().unwrap();
        let _directory_copy = publishing(&path).unwrap().0.try_clone().unwrap();
        drop(shown);
        assert!(!path.exists());
        reader.try_lock_shared().expect("retired preview unlocked");
    }

    #[test]
    fn ignores_stale_untrusted_or_unbounded_previews() {
        let home = Sandbox::new("wallpaper-errors");
        let path = home.join("display");
        let published = slide(&path, 255).present().unwrap();
        let link = home.join("symlink");
        symlink(&path, &link).unwrap();
        assert!(read(&link).is_none());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(read(&path).is_none());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        published.file.unlock().unwrap();
        assert!(read(&path).is_none());
        drop(published);

        let fifo = home.join("fifo");
        assert!(
            Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        assert!(read(&fifo).is_none());
        assert!(still(&fifo).is_none());

        for (width, height) in [(1, MAX_EDGE + 1), (MAX_EDGE + 1, 1), (2, 2)] {
            let mut invalid = slide(&path, 255);
            invalid.bytes = format!("P6\n{width} {height}\n255\n").into_bytes();
            if width != 2 {
                invalid.bytes.extend(vec![0; width * height * 3]);
            }
            let _guard = invalid.present().unwrap();
            assert!(read(&path).is_none());
        }
    }
}
