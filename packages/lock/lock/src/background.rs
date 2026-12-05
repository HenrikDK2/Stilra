//! The blurred wallpaper behind the lock screen.

use std::path::{Path, PathBuf};
use stilra_image::{Image, Mode, decode, render};

/// Blur works on a copy this many times smaller; scaling back up smooths it further.
const DOWNSCALE: usize = 8;

/// Box blur radius and passes on the small copy.
const RADIUS: usize = 2;
const PASSES: usize = 2;

/// Fill when no wallpaper can be read, as 0xRRGGBB.
const FALLBACK: u32 = 0x0014_161c;

/// Opaque `w` x `h` pixels: the blurred wallpaper, or a solid color.
pub fn blurred(w: usize, h: usize) -> Vec<u32> {
    let solid = || render(None, w, h, Mode::Solid, FALLBACK).unwrap_or_default();

    let Some(image) = wallpaper_path().and_then(|path| load(&path)) else {
        return solid();
    };

    let small = (w / DOWNSCALE).max(1);
    let tall = (h / DOWNSCALE).max(1);
    let Ok(mut pixels) = render(Some(&image), small, tall, Mode::Fill, FALLBACK) else {
        return solid();
    };

    for _ in 0..PASSES {
        box_blur(&mut pixels, small, tall);
    }

    let blurred = Image {
        width: small,
        height: tall,
        pixels,
    };

    render(Some(&blurred), w, h, Mode::Stretch, FALLBACK).unwrap_or_else(|_| solid())
}

fn load(path: &Path) -> Option<Image> {
    decode(&std::fs::read(path).ok()?).ok()
}

/// `LOCK_WALLPAPER`, else the `path` of the config's `wallpaper { }` block;
/// a directory yields its first file.
fn wallpaper_path() -> Option<PathBuf> {
    let path = std::env::var_os("LOCK_WALLPAPER")
        .map(PathBuf::from)
        .or_else(|| configured_path(&std::fs::read_to_string(config_file()?).ok()?))?;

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

fn config_file() -> Option<PathBuf> {
    Some(stilra_os::xdg::config_home()?.join("stilra/config"))
}

/// The `path = ...` line inside `wallpaper {` ... `}`.
fn configured_path(config: &str) -> Option<PathBuf> {
    let mut inside = false;

    for line in config.lines() {
        let line = line.split('#').next().unwrap_or_default().trim();

        if line.starts_with("wallpaper") && line.ends_with('{') {
            inside = true;
        } else if inside && line == "}" {
            inside = false;
        } else if inside
            && let Some((key, value)) = line.split_once('=')
            && key.trim() == "path"
        {
            return Some(expand_home(value.trim()));
        }
    }

    None
}

fn expand_home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), stilra_os::xdg::home()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(path),
    }
}

/// One horizontal and one vertical box blur pass over opaque pixels.
fn box_blur(pixels: &mut [u32], width: usize, height: usize) {
    let mut row = vec![0u32; width.max(height)];

    for y in 0..height {
        let line = &mut pixels[y * width..(y + 1) * width];
        blur_line(line, &mut row[..width]);
    }

    for x in 0..width {
        let mut column: Vec<u32> = (0..height).map(|y| pixels[y * width + x]).collect();
        blur_line(&mut column, &mut row[..height]);

        for (y, value) in column.into_iter().enumerate() {
            pixels[y * width + x] = value;
        }
    }
}

/// Averages each pixel with its neighbours within `RADIUS`, clamped at the ends.
fn blur_line(line: &mut [u32], scratch: &mut [u32]) {
    let last = line.len() - 1;

    for (index, out) in scratch.iter_mut().enumerate() {
        let from = index.saturating_sub(RADIUS);
        let to = (index + RADIUS).min(last);
        let count = (to - from + 1) as u32;
        let mut sums = [0u32; 3];

        for pixel in &line[from..=to] {
            for (channel, sum) in sums.iter_mut().enumerate() {
                *sum += pixel >> (16 - 8 * channel) & 255;
            }
        }

        *out = 0xff00_0000 | (sums[0] / count) << 16 | (sums[1] / count) << 8 | (sums[2] / count);
    }

    line.copy_from_slice(scratch);
}
