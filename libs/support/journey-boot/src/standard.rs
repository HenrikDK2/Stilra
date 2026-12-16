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

/// Copies the wallpaper into the case `home` and returns the standard config text.
pub fn config(repo: &Path, home: &Path) -> io::Result<String> {
    fs::copy(
        repo.join("scripts/fixtures/wallpaper.png"),
        home.join("standard-wallpaper.png"),
    )?;
    let template = fs::read_to_string(repo.join("scripts/fixtures/standard-config"))?;

    Ok(template.replace("{wallpaper}", SANDBOX_WALLPAPER))
}
