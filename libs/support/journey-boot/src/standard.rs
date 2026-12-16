//! The standard desktop of every booted case: built-in defaults plus the owner's wallpaper.
//!
//! The template is `scripts/fixtures/standard-config`, shared with `just session` so the two
//! cannot drift. A case's own config is appended after it and may add only what the case needs
//! functionally (apps to start, devices, timings), never how the desktop looks.

use std::fs;
use std::io;
use std::path::Path;

/// The wallpaper's path inside the sandbox (the case home is `/home/journey`).
const SANDBOX_WALLPAPER: &str = "/home/journey/standard-wallpaper.png";

/// Copies the wallpaper into the case `home` and returns the standard config text followed by
/// `case`. A case that needs a different backdrop brings its own `wallpaper {` block (a block
/// may be defined once) and then gets no standard one; say why next to that block.
pub fn config(repo: &Path, home: &Path, case: &str) -> io::Result<String> {
    fs::copy(
        repo.join("scripts/fixtures/wallpaper.png"),
        home.join("standard-wallpaper.png"),
    )?;
    let template = fs::read_to_string(repo.join("scripts/fixtures/standard-config"))?;

    if case.contains("wallpaper {") {
        return Ok(case.into());
    }

    Ok(template.replace("{wallpaper}", SANDBOX_WALLPAPER) + case)
}
