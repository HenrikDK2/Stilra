//! Image selection for one output: directory scan, ordering and decoding.

use crate::{Mode, Pictures, pictures::Placement};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use stilra_os_api::random;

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
pub fn has_image_extension(path: &std::path::Path) -> bool {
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

/// Failure while placing or rendering the next wallpaper frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaylistError {
    Place(crate::Error),
    RenderSolid(crate::Error),
}

impl std::fmt::Display for PlaylistError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Place(error) | Self::RenderSolid(error) => out.write_str(error),
        }
    }
}

impl std::error::Error for PlaylistError {}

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
            let skip = self
                .last
                .as_ref()
                .filter(|_| self.multiple())
                .and_then(|path| self.files.binary_search(path).ok());
            let choices = (self.files.len() - usize::from(skip.is_some())) as u64;
            // Xorshift visits 1..=u64::MAX. Discard an incomplete final group.
            let limit = u64::MAX - u64::MAX % choices;
            loop {
                self.advance_rng();
                if self.rng <= limit {
                    break;
                }
            }
            let draw = (self.rng % choices) as usize;
            self.index = draw + usize::from(skip.is_some_and(|index| draw >= index));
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
        let (_, bytes) = crate::pictures::read(self.last.as_ref()?).ok()?;
        let image = crate::decode(&bytes).ok()?;

        stilra_image_render::render_owned(image, width, height, self.mode, self.color).ok()
    }

    /// Render the next image at `size`. With `keep`, `pictures` holds its decoded pixels
    /// for another output that opens on the same file.
    ///
    /// Unreadable files are dropped. With no files left, renders the solid color.
    pub fn next(
        &mut self,
        size: (usize, usize),
        mut resume: Option<PathBuf>,
        pictures: &mut Pictures,
        keep: bool,
        mut skipped: impl FnMut(&Path, &str),
    ) -> Result<Vec<u32>, PlaylistError> {
        while !self.files.is_empty() {
            self.choose_index(resume.take());
            let path = &self.files[self.index];

            match pictures.decode(path) {
                Ok(picture) => {
                    let placement = Placement {
                        width: size.0,
                        height: size.1,
                        mode: self.mode,
                        color: self.color,
                    };
                    let pixels = pictures
                        .place(picture, keep, placement)
                        .map_err(PlaylistError::Place)?;
                    self.last = Some(path.clone());
                    self.index += 1;
                    return Ok(pixels);
                }
                Err(error) => {
                    skipped(path, &error);
                    self.files.remove(self.index);
                }
            }
        }

        let pixels = crate::render(None, size.0, size.1, Mode::Solid, self.color)
            .map_err(PlaylistError::RenderSolid)?;
        self.last = None;
        Ok(pixels)
    }
}

#[test]
fn random_play_is_balanced_when_skipping_the_last_slide() {
    let mut list = Playlist::new(None, Mode::Fill, 0, false);
    list.files = ["a", "b", "c"].map(PathBuf::from).to_vec();
    list.rng = 1;
    list.last = Some("b".into());
    let mut counts = [0i32; 3];
    for _ in 0..10000 {
        list.choose_index(None);
        counts[list.index] += 1;
    }
    assert_eq!(counts[1], 0);
    assert!((counts[2] - counts[0]).abs() < 500);
}

#[test]
fn last_changes_only_when_placement_succeeds() {
    let dir = stilra_test::Sandbox::new("playlist-last");
    let path = dir.join("a.ppm");
    std::fs::write(&path, b"P3 1 1 255 255 0 0").unwrap();
    let mut list = Playlist::new(Some(&path), Mode::Fill, 0x112233, true);
    let mut pictures = Pictures::default();

    let next = |list: &mut Playlist, pictures: &mut Pictures, size| {
        list.next(size, None, pictures, false, |_, _| {})
    };
    assert!(next(&mut list, &mut pictures, (0, 1)).is_err());
    assert!(list.last.is_none());
    assert_eq!(
        next(&mut list, &mut pictures, (1, 1)).unwrap(),
        [0xffff0000]
    );
    assert_eq!(list.last.as_ref(), Some(&path));
    std::fs::remove_file(path).unwrap();
    assert_eq!(
        next(&mut list, &mut pictures, (1, 1)).unwrap(),
        [0xff112233]
    );
    assert!(list.last.is_none());
}
