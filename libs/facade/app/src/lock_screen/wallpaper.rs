//! Wallpaper configuration for a sign-in account.

use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

use stilra_image::{Image, PackedPixels, decode};

/// Readable still wallpaper from an account's Stilra config.
///
/// ```no_run
/// use std::path::Path;
/// use stilra_app::lock_screen::wallpaper::Wallpaper;
/// let wallpaper = Wallpaper::load(Some(Path::new("/home/alice")));
/// ```
pub struct Wallpaper {
    image: Image,
    packed: Option<PackedPixels>,
    opaque: bool,
}

impl Wallpaper {
    /// Resolve relative paths and `~/` against the account's home directory.
    pub fn load(home: Option<&Path>) -> Option<Self> {
        let source = home
            .and_then(|home| read(&home.join(".config/stilra/config"), 1024 * 1024))
            .or_else(|| {
                read(
                    &PathBuf::from(std::env::var_os("STILRA_DEFAULT_CONFIG")?),
                    1024 * 1024,
                )
            })?;
        let source = std::str::from_utf8(&source).ok()?;
        let (_, value) =
            stilra_config::block_settings(source, "wallpaper").find(|(key, _)| *key == "path")?;

        if value.is_empty() || value == "@default" {
            return None;
        }

        let path = if Path::new(value).is_absolute() {
            PathBuf::from(value)
        } else {
            home?.join(value.strip_prefix("~/").unwrap_or(value))
        };

        if !path.is_dir() {
            return picture(&path);
        }

        let mut files: Vec<_> = fs::read_dir(path)
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .collect();
        files.sort();

        files.iter().find_map(|file| picture(file))
    }

    /// Compact the source after the outputs have built their backdrops.
    pub fn compact(&mut self) {
        if self.opaque && !self.image.pixels.is_empty() {
            self.packed = Some(PackedPixels::from_opaque(std::mem::take(
                &mut self.image.pixels,
            )));
        }
    }

    pub(super) fn raster(&mut self) -> &Image {
        if let Some(packed) = self.packed.take() {
            self.image.pixels = packed.into_pixels();
        }

        &self.image
    }
}

fn picture(path: &Path) -> Option<Wallpaper> {
    let image = decode(&read(path, 64 * 1024 * 1024)?).ok()?;
    let opaque = image.pixels.iter().all(|pixel| pixel >> 24 == 255);

    Some(Wallpaper {
        image,
        packed: None,
        opaque,
    })
}

pub(super) fn read(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let metadata = fs::metadata(path).ok()?;

    if !metadata.is_file() || metadata.len() > limit {
        return None;
    }

    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .ok()?;

    (bytes.len() as u64 <= limit).then_some(bytes)
}
