//! Image selection for one output: directory scan, ordering and decoding.

use crate::options::Settings;
use shared_image::Mode;
use std::{collections::HashSet, io::Read, path::PathBuf};

/// File extensions the image decoder understands, compared case-insensitively.
const IMAGE_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "pgm", "ppm", "pnm"];

/// Source of random seed bytes.
const RANDOM_DEVICE: &str = "/dev/urandom";

/// Images of one output and the position in them.
pub struct Playlist {
    /// Sorted, so a resumed file can be found by binary search.
    files: Vec<PathBuf>,
    index: usize,
    /// File returned by the last successful `next`.
    pub last: Option<PathBuf>,
    /// Xorshift state; never zero.
    rng: u64,
    sorted: bool,
}

/// Whether `path` has an image file extension.
fn has_image_extension(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            IMAGE_EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// Collect image files below `root`, following each directory once.
fn scan_directory(root: &std::path::Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    let mut visited = HashSet::new();

    while let Some(directory) = pending.pop() {
        let Ok(canonical) = directory.canonicalize() else {
            continue;
        };

        if !visited.insert(canonical) {
            continue;
        }

        let Ok(entries) = directory.read_dir() else {
            continue;
        };

        for entry in entries.flatten() {
            let path = entry.path();

            if path.is_dir() {
                pending.push(path);
            } else if path.is_file() && has_image_extension(&path) {
                files.push(path);
            }
        }
    }

    files
}

fn random_seed() -> u64 {
    let mut seed = [0; 8];
    let _ = std::fs::File::open(RANDOM_DEVICE).and_then(|mut device| device.read_exact(&mut seed));

    u64::from_ne_bytes(seed).max(1)
}

impl Playlist {
    pub fn new(settings: &Settings) -> Self {
        let mut files = match &settings.path {
            Some(_) if settings.mode == Mode::Solid => Vec::new(),
            Some(root) if root.is_dir() => scan_directory(root),
            Some(root) => vec![root.clone()],
            None => Vec::new(),
        };

        files.sort();

        Self {
            files,
            index: 0,
            last: None,
            rng: random_seed(),
            sorted: settings.sorted,
        }
    }

    pub fn multiple(&self) -> bool {
        self.files.len() > 1
    }

    /// Choose `self.index`: the resumed file, the next sorted one or a random one.
    fn choose_index(&mut self, resume: Option<PathBuf>) {
        let resumed = resume.and_then(|path| self.files.binary_search(&path).ok());

        if let Some(index) = resumed {
            self.index = index;
        } else if self.sorted {
            self.index %= self.files.len();
        } else {
            self.advance_rng();
            self.index = self.rng as usize % self.files.len();

            // Avoid showing the same image twice in a row.
            if self.multiple() && self.last.as_ref() == Some(&self.files[self.index]) {
                self.index = (self.index + 1) % self.files.len();
            }
        }
    }

    fn advance_rng(&mut self) {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
    }

    /// Render the next image at `width` x `height`.
    ///
    /// Unreadable files are dropped. With no files left, renders the solid color.
    pub fn next(
        &mut self,
        settings: &Settings,
        width: usize,
        height: usize,
        mut resume: Option<PathBuf>,
    ) -> Result<Vec<u32>, String> {
        while !self.files.is_empty() {
            self.choose_index(resume.take());
            let path = &self.files[self.index];
            let decoded = std::fs::read(path)
                .map_err(|error| error.to_string())
                .and_then(|bytes| shared_image::decode(&bytes).map_err(String::from));

            match decoded {
                Ok(image) => {
                    self.last = Some(path.clone());
                    self.index += 1;

                    return shared_image::render(
                        Some(&image),
                        width,
                        height,
                        settings.mode,
                        settings.color,
                    )
                    .map_err(String::from);
                }
                Err(error) => {
                    eprintln!("wallpaper: {}: {error}", path.display());
                    self.files.remove(self.index);
                }
            }
        }

        shared_image::render(None, width, height, Mode::Solid, settings.color).map_err(String::from)
    }
}
