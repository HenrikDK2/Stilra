//! Nothing stored in git that is evidence: images, frame dumps and profile bundles.
//!
//! Frames go to `<target>/journey-shots/` and stay out of git. Product assets and decoder test
//! inputs are named below with the reason; everything else fails.

use crate::common::{Result, git, repo};
use std::path::Path;

const EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "gif", "bmp", "ppm", "pgm", "pnm", "tga", "avif", "tif", "tiff",
    "raw", "rgba", "bgra", "yuv", "dump", "dmp", "zip", "trace", "mp4", "webm", "mkv", "mov",
];

const JPEG: &str = "wallpaper worker: shared-output scaling and reload across JPEG sampling modes";

/// Tracked files or directories (prefix) that may match: path, reason.
const ALLOWED: &[(&str, &str)] = &[
    (
        "libs/toolkit/image/tests/images/",
        "decoder inputs: the test needs the encoded bytes",
    ),
    (
        "packages/stilra-wallpaper/main/tests/images/1x1-baseline.jpg",
        JPEG,
    ),
    (
        "packages/stilra-wallpaper/main/tests/images/1x1-progressive.jpg",
        JPEG,
    ),
    (
        "packages/stilra-wallpaper/main/tests/images/2x1-baseline.jpg",
        JPEG,
    ),
    (
        "packages/stilra-wallpaper/main/tests/images/2x1-progressive.jpg",
        JPEG,
    ),
    (
        "packages/stilra-wallpaper/main/tests/images/2x2-baseline.jpg",
        JPEG,
    ),
    (
        "packages/stilra-wallpaper/main/tests/images/2x2-progressive.jpg",
        JPEG,
    ),
    ("packages/stilra-wallpaper/main/tests/images/gray.jpg", JPEG),
    (
        "tools/fixtures/wallpaper.png",
        "standard wallpaper of journeys and agent screenshots (the owner's own)",
    ),
];

fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map_or(String::new(), |(_, extension)| extension.to_lowercase())
}

fn allowed(name: &str, path: &str) -> bool {
    if path.ends_with('/') {
        name.starts_with(path)
    } else {
        name == path
    }
}

pub fn check() -> Result<Vec<String>> {
    let mut problems = Vec::new();
    let mut used = vec![false; ALLOWED.len()];
    let names = git::working_files(&[])?;

    for name in names.iter().filter(|name| Path::new(name).is_file()) {
        problems.extend(repo::layout_problem(name));

        if EXTENSIONS.contains(&extension(name).as_str()) {
            match ALLOWED.iter().position(|(path, _)| allowed(name, path)) {
                Some(index) => used[index] = true,
                None => problems.push(format!(
                    "{name}: stored image, dump or bundle; evidence stays out of git"
                )),
            }
        }
    }

    for ((prefix, _), used) in ALLOWED.iter().zip(&used) {
        if !used {
            problems.push(format!(
                "allowlist entry {prefix} matches no file; remove it"
            ));
        }
    }

    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_exceptions_require_the_complete_name() {
        let permitted = |name| ALLOWED.iter().any(|(path, _)| allowed(name, path));
        assert!(permitted("tools/fixtures/wallpaper.png"));
        assert!(!permitted("tools/fixtures/wallpaper.png.preview.png"));
        assert!(permitted(
            "packages/stilra-wallpaper/main/tests/images/gray.jpg"
        ));
        assert!(!permitted(
            "packages/stilra-wallpaper/main/tests/images/gray.jpg.preview.jpg"
        ));
        assert!(permitted("libs/toolkit/image/tests/images/decodes.png"));
        assert!(!permitted(
            "libs/toolkit/image/tests/images-other/decodes.png"
        ));
    }
}
