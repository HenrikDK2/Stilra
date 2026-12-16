//! The account's configured wallpaper: path, placement mode and color, as the desktop reads them.

use super::Wallpaper;
use std::{
    fs::{self, File},
    io::Read,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};
use stilra_config::{Alpha, Color};
use stilra_image::{Mode, decode, decode_within, published::DEFAULT_COLOR};

/// Largest source the greeter decodes for an account that has not signed in yet.
const GREETER_PIXELS: usize = 16 * 1024 * 1024;

/// Limits for reading as a privileged process: files must be regular, owned by the account and
/// inside its home, and small.
pub(super) struct Confined {
    home: PathBuf,
    uid: u32,
}

pub(super) fn load_confined(home: &Path, uid: u32) -> Option<Wallpaper> {
    let confined = Confined {
        home: home.canonicalize().ok()?,
        uid,
    };

    load(Some(home), Some(&confined))
}

/// The wallpaper block's path, mode and color; later settings win, as on the desktop.
fn settings(source: &str) -> (Option<&str>, Mode, u32) {
    let (mut path, mut mode, mut color) = (None, Mode::Fill, DEFAULT_COLOR);

    for (key, value) in stilra_config::block_settings(source, "wallpaper") {
        match key {
            "path" => path = (!value.is_empty() && value != "@default").then_some(value),
            "mode" => mode = Mode::parse(value).unwrap_or(mode),
            "color" => color = Color::parse(value, Alpha::Never).map_or(color, Color::rgb),
            _ => {}
        }
    }

    (path, mode, color)
}

pub(super) fn load(home: Option<&Path>, confined: Option<&Confined>) -> Option<Wallpaper> {
    let config_home = home.map(|home| home.join(".config"));
    let source = stilra_config::read_user_config(config_home.as_deref(), 1024 * 1024).ok()?;
    let (value, mode, color) = settings(&source);

    let Some(value) = value.filter(|_| mode != Mode::Solid) else {
        return Some(Wallpaper::solid(color));
    };

    let path = if Path::new(value).is_absolute() {
        PathBuf::from(value)
    } else {
        home?.join(value.strip_prefix("~/").unwrap_or(value))
    };

    let image = if path.is_dir() {
        let mut files: Vec<_> = fs::read_dir(path)
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .collect();
        files.sort_unstable();

        files.iter().find_map(|file| picture(file, confined))
    } else {
        picture(&path, confined)
    }?;

    Some(Wallpaper::picture(image, mode, color))
}

fn picture(path: &Path, confined: Option<&Confined>) -> Option<stilra_image::Image> {
    match confined {
        None => decode(&super::read(path, 64 * 1024 * 1024)?),
        Some(confined) => decode_within(
            &read_confined(path, confined, 64 * 1024 * 1024)?,
            GREETER_PIXELS,
        ),
    }
    .ok()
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

pub(super) fn read_file(file: File, limit: u64) -> Option<Vec<u8>> {
    if file.metadata().ok()?.len() > limit {
        return None;
    }

    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;

    (bytes.len() as u64 <= limit).then_some(bytes)
}
