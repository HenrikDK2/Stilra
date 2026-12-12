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
    const LINUX_PATH_MAX: usize = 4096;

    // A readable directory need not be searchable. If even the selected path
    // cannot be resolved, keep testing each neighbor with its full path.
    let searchable = path.is_file();
    let mut paths: Vec<_> = path
        .parent()
        .and_then(|folder| fs::read_dir(folder).ok())
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            if !supported_path(&path) {
                return None;
            }

            // Symlinks need their target type. Linux can also enumerate names
            // whose complete path would exceed the kernel's lookup limit.
            let regular = if searchable
                && path.as_os_str().len() < LINUX_PATH_MAX
                && let Ok(kind) = entry.file_type()
                && !kind.is_symlink()
            {
                kind.is_file()
            } else {
                path.is_file()
            };

            regular.then_some(path)
        })
        .collect();
    // Every entry came from the same directory. Only the final component can differ.
    paths.sort_unstable_by(|a, b| a.as_os_str().cmp(b.as_os_str()));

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

#[test]
fn neighbors_preserve_path_order_links_and_missing_selection() {
    use std::{
        env,
        ffi::OsStr,
        os::unix::{ffi::OsStrExt, fs::symlink},
    };

    let dir = stilra_os::file_tree::Stage::with_prefix(&env::temp_dir(), ".neighbors-").unwrap();
    let root = dir.path();
    let first = root.join("a.png");
    let last = root.join(OsStr::from_bytes(b"\xff.JPG"));
    let link = root.join("b.png");
    let missing = root.join("c.png");
    fs::write(&first, []).unwrap();
    fs::write(&last, []).unwrap();
    symlink(&first, &link).unwrap();
    symlink(&missing, root.join("broken.png")).unwrap();
    fs::create_dir(root.join("folder.png")).unwrap();
    fs::write(root.join("other.txt"), []).unwrap();

    let (paths, selected) = neighbors(link.clone());
    assert_eq!(selected, 1);
    assert_eq!(paths, [first.clone(), link.clone(), last.clone()]);

    let (paths, selected) = neighbors(missing.clone());
    assert_eq!(selected, 2);
    assert_eq!(paths, [first, link, missing, last]);
}
