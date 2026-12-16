//! Wallpaper configuration for a sign-in account.

use std::{
    fs::{self, File},
    io::Read,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use stilra_image::{Image, PackedPixels, decode, decode_within};

/// Largest source the greeter decodes for an account that has not signed in yet.
const GREETER_PIXELS: usize = 16 * 1024 * 1024;

/// Limits for reading as a privileged process: files must be regular, owned by the account and
/// inside its home, and small.
struct Confined {
    home: PathBuf,
    uid: u32,
}

/// Readable still wallpaper from an account's Stilra config.
///
/// ```no_run
/// use std::path::Path;
/// use stilra_lock_screen::wallpaper::Wallpaper;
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
        Self::load_confined(home, None)
    }

    /// Load for the greeter, which runs as another user before sign-in. Only regular files owned
    /// by `uid` and inside its home are read, links are not followed out of it, and the source is
    /// limited to 16 megapixels.
    pub fn load_for_account(home: Option<&Path>, uid: u32) -> Option<Self> {
        let home = home?;
        let confined = Confined {
            home: home.canonicalize().ok()?,
            uid,
        };

        Self::load_confined(Some(home), Some(&confined))
    }

    fn load_confined(home: Option<&Path>, confined: Option<&Confined>) -> Option<Self> {
        let config_home = home.map(|home| home.join(".config"));
        let source = stilra_config::read_user_config(config_home.as_deref(), 1024 * 1024).ok()?;
        let (_, value) =
            stilra_config::block_settings(&source, "wallpaper").find(|(key, _)| *key == "path")?;

        if value.is_empty() || value == "@default" {
            return None;
        }

        let path = if Path::new(value).is_absolute() {
            PathBuf::from(value)
        } else {
            home?.join(value.strip_prefix("~/").unwrap_or(value))
        };

        if !path.is_dir() {
            return picture(&path, confined);
        }

        let mut files: Vec<_> = fs::read_dir(path)
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .collect();
        files.sort_unstable();

        files.iter().find_map(|file| picture(file, confined))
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

fn picture(path: &Path, confined: Option<&Confined>) -> Option<Wallpaper> {
    let image = match confined {
        None => decode(&read(path, 64 * 1024 * 1024)?),
        Some(confined) => decode_within(
            &read_confined(path, confined, 64 * 1024 * 1024)?,
            GREETER_PIXELS,
        ),
    }
    .ok()?;
    let opaque = image.pixels.iter().all(|pixel| pixel >> 24 == 255);

    Some(Wallpaper {
        image,
        packed: None,
        opaque,
    })
}

/// Follows links like the account itself would. A pipe or device is rejected without blocking.
pub(super) fn read(path: &Path, limit: u64) -> Option<Vec<u8>> {
    read_file(stilra_sys::fs::open_regular_follow_links(path).ok()?, limit)
}

fn read_confined(path: &Path, confined: &Confined, limit: u64) -> Option<Vec<u8>> {
    let real = path.canonicalize().ok()?;

    if !real.starts_with(&confined.home) {
        return None;
    }

    let file = stilra_sys::fs::open_regular(&real).ok()?;

    (file.metadata().ok()?.uid() == confined.uid).then_some(())?;
    read_file(file, limit)
}

fn read_file(file: File, limit: u64) -> Option<Vec<u8>> {
    if file.metadata().ok()?.len() > limit {
        return None;
    }

    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;

    (bytes.len() as u64 <= limit).then_some(bytes)
}
