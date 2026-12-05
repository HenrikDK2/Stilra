//! The blurred wallpaper behind the lock screen.

use std::path::{Path, PathBuf};
use stilra_app::lock_screen::Backdrop;
use stilra_image::{BackdropBlur, Image, decode};

/// Fill when no wallpaper can be read, as 0xRRGGBB.
const FALLBACK: u32 = 0x0014_161c;

/// Opaque `w` x `h` pixels: the blurred wallpaper, or a solid color.
pub fn blurred(w: usize, h: usize) -> Backdrop {
    let Some(image) = wallpaper_path().and_then(|path| load(&path)) else {
        return Backdrop::Solid(FALLBACK);
    };

    BackdropBlur::default()
        .background(FALLBACK)
        .render(&image, (w, h))
        .map(Backdrop::Image)
        .unwrap_or(Backdrop::Solid(FALLBACK))
}

fn load(path: &Path) -> Option<Image> {
    decode(&std::fs::read(path).ok()?).ok()
}

/// `LOCK_WALLPAPER`, else the `path` of the config's `wallpaper { }` block;
/// a directory yields its first file.
fn wallpaper_path() -> Option<PathBuf> {
    let path = std::env::var_os("LOCK_WALLPAPER")
        .map(PathBuf::from)
        .or_else(|| {
            configured_path(&std::fs::read_to_string(stilra_config::default_path()?).ok()?)
        })?;

    if path.is_dir() {
        let mut files: Vec<_> = std::fs::read_dir(&path)
            .ok()?
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|file| file.is_file())
            .collect();
        files.sort();

        return files.into_iter().next();
    }

    Some(path)
}

/// The `path = ...` line inside `wallpaper {` ... `}`.
fn configured_path(config: &str) -> Option<PathBuf> {
    let (_, value) =
        stilra_config::block_settings(config, "wallpaper").find(|(key, _)| *key == "path")?;

    (!value.is_empty() && value != "@default").then(|| expand_home(value))
}

fn expand_home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), stilra_os::xdg::home()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(path),
    }
}
