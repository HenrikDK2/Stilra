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

/// Tracked files or directories (prefix) that may match: path, reason.
const ALLOWED: &[(&str, &str)] = &[
    (
        "libs/toolkit/image/tests/images/",
        "decoder inputs: the test needs the encoded bytes",
    ),
    (
        "packages/stilra-wm/wm-wallpaper/tests/images/",
        "wallpaper decoder inputs: the test needs the encoded bytes",
    ),
    (
        "scripts/fixtures/wallpaper.png",
        "standard wallpaper of journeys and agent screenshots (the owner's own)",
    ),
];

fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map_or(String::new(), |(_, extension)| extension.to_lowercase())
}

pub fn check() -> Result<Vec<String>> {
    let mut problems = Vec::new();
    let mut used = vec![false; ALLOWED.len()];
    let names = git::working_files(&[])?;

    for name in names.iter().filter(|name| Path::new(name).is_file()) {
        problems.extend(repo::layout_problem(name));

        if EXTENSIONS.contains(&extension(name).as_str()) {
            match ALLOWED
                .iter()
                .position(|(prefix, _)| name.starts_with(prefix))
            {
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
