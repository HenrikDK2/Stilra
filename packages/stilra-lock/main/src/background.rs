//! The blurred wallpaper behind the lock screen.

use std::path::{Path, PathBuf};
use stilra_config::{Alpha, Color};
use stilra_image::{BackdropBlur, Image, Mode, render, wallpaper};
use stilra_lock_screen::Backdrop;

/// Opaque lock pixels. Use the already placed, blurred desktop slide whenever
/// possible. The lock surface can be smaller than the wallpaper's pixel buffer.
pub fn blurred(
    compositor: Option<u32>,
    output: u32,
    w: usize,
    h: usize,
    fallback: u32,
) -> Backdrop {
    let explicit = stilra_sys::test_var!("LOCK_WALLPAPER").map(PathBuf::from);

    if explicit.is_none()
        && let Some(image) = compositor.and_then(|pid| wallpaper::current(pid, output))
    {
        return render(Some(&image), w, h, Mode::Stretch, fallback)
            .map(Backdrop::Image)
            .unwrap_or(Backdrop::Solid(fallback));
    }

    let (path, mode, color) = match explicit {
        Some(path) => (Some(path), Mode::Fill, fallback),
        None => configured(fallback),
    };
    if mode == Mode::Solid {
        return Backdrop::Solid(color);
    }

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

fn configured(fallback: u32) -> (Option<PathBuf>, Mode, u32) {
    let mut path = None;
    let mut mode = Mode::Fill;
    let mut color = fallback;
    let config =
        stilra_config::read_user_config(stilra_os::xdg::config_home().as_deref(), 1024 * 1024)
            .unwrap_or_default();

    let enabled = config.lines().rev().find_map(|line| {
        let (key, value) = stilra_config::uncomment(line).split_once('=')?;
        (key.trim() == "wallpaper").then(|| value.trim() != "off")
    });
    if enabled == Some(false) {
        return (None, Mode::Solid, fallback);
    }

    for (key, value) in stilra_config::block_settings(&config, "wallpaper") {
        match key {
            "path" => path = (!value.is_empty() && value != "@default").then(|| expand_home(value)),
            "mode" => mode = Mode::parse(value).unwrap_or(Mode::Fill),
            "color" => color = Color::parse(value, Alpha::Never).map_or(fallback, Color::rgb),
            _ => {}
        }
    }

    (path, mode, color)
}

fn expand_home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), stilra_os::xdg::home()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(path),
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
