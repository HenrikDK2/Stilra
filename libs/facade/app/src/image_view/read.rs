use std::{
    fs,
    path::{Path, PathBuf},
};

use stilra_image::Image;

/// File extensions for the still formats supported by the viewer.
pub const FORMATS: &[(&str, &[&str])] = &[
    ("PNG", &["png"]),
    ("JPEG", &["jpg", "jpeg", "jpe"]),
    ("GIF", &["gif"]),
    ("BMP", &["bmp"]),
    ("ICO", &["ico"]),
    ("WebP", &["webp"]),
    ("TIFF", &["tiff", "tif"]),
    ("Portable anymap", &["pnm", "pbm", "pgm", "ppm"]),
];

/// Whether the path has a supported image extension.
pub fn supported_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            FORMATS.iter().any(|(_, extensions)| {
                extensions
                    .iter()
                    .any(|candidate| ext.eq_ignore_ascii_case(candidate))
            })
        })
}

/// List supported neighboring files and the selected index. Keep a missing requested path visible.
pub fn neighbors(path: PathBuf) -> (Vec<PathBuf>, usize) {
    let mut paths: Vec<_> = path
        .parent()
        .and_then(|folder| fs::read_dir(folder).ok())
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|candidate| supported_path(candidate) && candidate.is_file())
        .collect();
    paths.sort_unstable();

    let index = match paths.binary_search(&path) {
        Ok(index) => index,
        Err(index) => {
            paths.insert(index, path);
            index
        }
    };

    (paths, index)
}

pub(super) fn image(path: &Path) -> Option<Image> {
    // Match the existing decoded budget of 64 Mi pixels at four bytes each.
    const MAX_ENCODED: u64 = 256 << 20;
    let bytes = stilra_sys::fs::read_regular_limited(path, MAX_ENCODED).ok()?;
    let mut image = stilra_image::decode(&bytes).ok()?;

    for pixel in &mut image.pixels {
        let alpha = *pixel >> 24;

        if alpha != 255 {
            let background = (255 - alpha) * 24;
            let red = (((*pixel >> 16) & 255) * alpha + background + 127) / 255;
            let green = (((*pixel >> 8) & 255) * alpha + background + 127) / 255;
            let blue = ((*pixel & 255) * alpha + background + 127) / 255;
            *pixel = 0xff00_0000 | (red << 16) | (green << 8) | blue;
        }
    }

    Some(image)
}
