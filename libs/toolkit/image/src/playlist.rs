//! Image selection for one output: directory scan, ordering and decoding.

use crate::Mode;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use stilra_os::random;

/// File extensions included in wallpaper folder scans, compared case-insensitively.
const IMAGE_EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "webp", "pgm", "ppm", "pnm"];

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
    mode: Mode,
    color: u32,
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

            let Ok(kind) = std::fs::metadata(&path) else {
                continue;
            };

            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() && has_image_extension(&path) {
                files.push(path);
            }
        }
    }

    files
}

fn random_seed() -> u64 {
    let seed = random::bytes().unwrap_or([0; 8]);

    u64::from_ne_bytes(seed).max(1)
}

impl Playlist {
    pub fn new(path: Option<&Path>, mode: Mode, color: u32, sorted: bool) -> Self {
        let mut files = match path {
            Some(_) if mode == Mode::Solid => Vec::new(),
            Some(root) if root.is_dir() => scan_directory(root),
            Some(root) => vec![root.to_owned()],
            None => Vec::new(),
        };

        files.sort_unstable();

        Self {
            files,
            index: 0,
            last: None,
            rng: random_seed(),
            sorted,
            mode,
            color,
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

    /// Decode and render the file returned by the last `next` again, so a screen can
    /// keep no copy of the image it shows. `None` when nothing was shown or it is unreadable.
    pub fn reload_last(&self, width: usize, height: usize) -> Option<Vec<u32>> {
        let bytes = std::fs::read(self.last.as_ref()?).ok()?;
        let image = crate::decode(&bytes).ok()?;

        crate::scale::render_owned(image, width, height, self.mode, self.color).ok()
    }

    /// Render the next image at `width` x `height`.
    ///
    /// Unreadable files are dropped. With no files left, renders the solid color.
    pub fn next(
        &mut self,
        width: usize,
        height: usize,
        mut resume: Option<PathBuf>,
        mut skipped: impl FnMut(&Path, &str),
    ) -> Result<Vec<u32>, String> {
        while !self.files.is_empty() {
            self.choose_index(resume.take());
            let path = &self.files[self.index];
            let bytes = {
                let _read = stilra_trace::profile::span!("service:image-read");
                std::fs::read(path)
            };

            let decoded = bytes.map_err(|error| error.to_string()).and_then(|bytes| {
                let _decode = stilra_trace::profile::span!(
                    "wallpaper-decode",
                    [bytes.len() as u64, bytes.capacity() as u64, 0, 0]
                );
                crate::decode(&bytes).map_err(String::from)
            });

            match decoded {
                Ok(image) => {
                    self.last = Some(path.clone());
                    self.index += 1;

                    let _place = stilra_trace::profile::span!(
                        "wallpaper-place",
                        [
                            image.pixels.capacity() as u64 * 4,
                            width as u64 * height as u64 * 4,
                            self.mode as u64,
                            0
                        ]
                    );
                    return crate::scale::render_owned(image, width, height, self.mode, self.color)
                        .map_err(String::from);
                }
                Err(error) => {
                    skipped(path, &error);
                    self.files.remove(self.index);
                }
            }
        }

        crate::render(None, width, height, Mode::Solid, self.color).map_err(String::from)
    }
}
