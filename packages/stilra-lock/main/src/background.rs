//! The blurred wallpaper behind the lock screen.

use std::path::{Path, PathBuf};
use stilra_image::{BackdropBlur, Image, Mode, render, wallpaper};
use stilra_lock_screen::{Backdrop, wallpaper::Configured};

/// The output a background is for.
pub struct Monitor {
    pub id: u32,
    pub connector: String,
    /// Make, model and serial.
    pub description: String,
}

/// The slide the desktop shows on `monitor`, already placed and blurred, as opaque pixels. The
/// lock surface can be smaller than the wallpaper's pixel buffer.
pub fn shown(
    compositor: Option<u32>,
    monitor: Option<&Monitor>,
    (w, h): (usize, usize),
    fallback: u32,
) -> Option<Backdrop> {
    if explicit().is_some() {
        return None;
    }

    let image = wallpaper::current(compositor?, monitor?.id)?;

    Some(
        render(Some(&image), w, h, Mode::Stretch, fallback)
            .map(Backdrop::Image)
            .unwrap_or(Backdrop::Solid(fallback)),
    )
}

/// The picture a test asks for.
pub fn explicit() -> Option<PathBuf> {
    stilra_sys::test_var!("LOCK_WALLPAPER").map(PathBuf::from)
}

/// The picture the config names for `monitor`, blurred, while the desktop shows none there.
pub fn configured(monitor: Option<&Monitor>, (w, h): (usize, usize), fallback: u32) -> Backdrop {
    let Configured { path, mode, color } = match explicit() {
        Some(path) => Configured {
            path: Some(path),
            mode: Mode::Fill,
            color: None,
        },
        None => settings(monitor),
    };
    let color = color.unwrap_or(fallback);

    let Some(mut image) = path.as_deref().and_then(|path| load(path, (w, h))) else {
        return Backdrop::Solid(color);
    };

    if mode != Mode::Fill {
        let Ok(pixels) = render(Some(&image), w, h, mode, color) else {
            return Backdrop::Solid(color);
        };
        image = Image {
            width: w,
            height: h,
            pixels,
        };
    }

    BackdropBlur::default()
        .background(color)
        .render_owned(image, (w, h))
        .map(Backdrop::Image)
        .unwrap_or(Backdrop::Solid(color))
}

fn load(path: &Path, fit: (usize, usize)) -> Option<Image> {
    if !path.is_dir() {
        return wallpaper::still_for(path, Some(fit));
    }

    // The desktop's last picture, as the login screen shows it.
    if let Some(shown) = stilra_image::shown::latest().filter(|file| file.starts_with(path))
        && let Some(image) = wallpaper::still_for(&shown, Some(fit))
    {
        return Some(image);
    }

    // Only the companion scans a whole slideshow. Without it, preserve the
    // sorted fallback on small directories and bound work on the lock path.
    let mut candidates: Vec<_> = std::fs::read_dir(path)
        .ok()?
        .take(1024)
        .flatten()
        .map(|entry| entry.path())
        .filter(|file| wallpaper::has_image_extension(file) && file.is_file())
        .collect();
    candidates.sort_unstable();
    candidates
        .iter()
        .take(3)
        .find_map(|file| wallpaper::still_for(file, Some(fit)))
}

fn settings(monitor: Option<&Monitor>) -> Configured {
    let source =
        stilra_config::read_user_config(stilra_os::xdg::config_home().as_deref(), 1024 * 1024)
            .unwrap_or_default();

    let home = stilra_os::xdg::home();

    match monitor {
        Some(monitor) => Configured::for_monitor(
            &source,
            home.as_deref(),
            &monitor.connector,
            &monitor.description,
        ),
        None => Configured::parse(&source, home.as_deref()),
    }
}

#[test]
fn fallback_skips_metadata_and_broken_pictures() {
    let dir = std::env::temp_dir().join(stilra_os::random::hex(12).unwrap());
    std::fs::create_dir(&dir).unwrap();
    for name in ["a", "b.txt", "c.json", "d.png"] {
        std::fs::write(dir.join(name), b"bad").unwrap();
    }
    std::fs::write(dir.join("e.PPM"), b"P3 1 1 255 255 0 0").unwrap();
    assert_eq!(load(&dir, (1, 1)).unwrap().pixels, [0xffff0000]);
    std::fs::remove_dir_all(dir).unwrap();
}
