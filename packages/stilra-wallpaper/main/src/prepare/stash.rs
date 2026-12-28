//! Off-heap storage for the picture currently on screen during a slideshow interval.

use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use stilra_wlclient::monotonic_ns;

/// Pixels transferred per chunk between heap and scratch file (32 KiB on stack).
const CHUNK_PIXELS: usize = 8 * 1024;
const CHUNK_BYTES: usize = CHUNK_PIXELS * size_of::<u32>();

static NEXT_SCRATCH: AtomicU64 = AtomicU64::new(0);

struct Entry {
    generation: u64,
    size: (usize, usize),
    file: File,
}

/// Holds at most one unlinked scratch file per rotating output so idle slideshows keep
/// zero decoded pixel bytes in process memory while still transitioning from the exact
/// pixels shown on screen.
#[derive(Default)]
pub struct Stash {
    dir: Option<PathBuf>,
    entries: BTreeMap<u32, Entry>,
}

impl Stash {
    /// Store scratch files below `$XDG_CACHE_HOME/stilra` (or `$HOME/.cache/stilra`).
    pub fn new() -> Self {
        Self {
            dir: cache_dir(),
            entries: BTreeMap::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn in_dir(dir: PathBuf) -> Self {
        Self {
            dir: Some(dir),
            entries: BTreeMap::new(),
        }
    }

    /// Persist `pixels` for output `id` in an unlinked scratch file, replacing any older slide.
    pub fn save(&mut self, id: u32, generation: u64, size: (usize, usize), pixels: &[u32]) {
        self.entries.remove(&id);

        if size.0.checked_mul(size.1) != Some(pixels.len()) {
            return;
        }

        let Some(dir) = self.dir.as_deref() else {
            return;
        };

        match write_scratch(dir, pixels) {
            Ok(file) => {
                self.entries.insert(
                    id,
                    Entry {
                        generation,
                        size,
                        file,
                    },
                );
            }
            Err(error) => {
                stilra_log::warn!("app", "wallpaper: stash slide: {error}");
            }
        }
    }

    /// Read back and release the stashed pixels for `id` when generation and size still match.
    pub fn take(&mut self, id: u32, generation: u64, size: (usize, usize)) -> Option<Vec<u32>> {
        let mut entry = self.entries.remove(&id)?;

        if entry.generation != generation || entry.size != size {
            return None;
        }

        let count = size.0.checked_mul(size.1)?;
        entry.file.seek(SeekFrom::Start(0)).ok()?;

        let mut pixels = Vec::with_capacity(count);
        let mut buf = [0u8; CHUNK_BYTES];
        let mut remaining = count;

        while remaining > 0 {
            let batch = remaining.min(CHUNK_PIXELS);
            let bytes = &mut buf[..batch * size_of::<u32>()];
            entry.file.read_exact(bytes).ok()?;

            for &slot in bytes.as_chunks::<{ size_of::<u32>() }>().0 {
                pixels.push(u32::from_ne_bytes(slot));
            }

            remaining -= batch;
        }

        Some(pixels)
    }

    /// Drop any stashed slide for a reset or disconnected output.
    pub fn discard(&mut self, id: u32) {
        self.entries.remove(&id);
    }
}

fn cache_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join(".cache"))
        })?;

    base.is_absolute().then(|| base.join("stilra"))
}

fn write_scratch(dir: &Path, pixels: &[u32]) -> io::Result<File> {
    fs::create_dir_all(dir)?;
    let mut file = open_scratch(dir)?;
    let mut buf = [0u8; CHUNK_BYTES];

    for chunk in pixels.chunks(CHUNK_PIXELS) {
        for (&pixel, slot) in chunk
            .iter()
            .zip(buf.as_chunks_mut::<{ size_of::<u32>() }>().0)
        {
            *slot = pixel.to_ne_bytes();
        }

        file.write_all(&buf[..size_of_val(chunk)])?;
    }

    Ok(file)
}

fn open_scratch(dir: &Path) -> io::Result<File> {
    match stilra_sys::fs::scratch_file(dir) {
        Ok(file) => Ok(file),
        Err(_) => open_unlinked(dir),
    }
}

/// Fallback for filesystems without `O_TMPFILE`: create a private file and unlink it immediately.
fn open_unlinked(dir: &Path) -> io::Result<File> {
    let seq = NEXT_SCRATCH.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!(
        ".wallpaper-slide-{}-{}-{seq}",
        std::process::id(),
        monotonic_ns()
    ));
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    fs::remove_file(&path)?;

    Ok(file)
}

#[cfg(test)]
mod tests;
