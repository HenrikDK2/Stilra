//! Immutable wallpaper fixtures shared across private bench sessions (bench_wallpaper_fixture.py).

use super::Ctx;
use crate::common::Result;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const SEED: &str = "29";

fn generate(ctx: &Ctx, target: &Path) -> Result<()> {
    let status = Command::new(&ctx.exe)
        .args(["wallpaper", &ctx.size, SEED])
        .arg(target)
        .status()
        .map_err(|e| format!("{}: {e}", ctx.exe.display()))?;

    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("wm-bench wallpaper failed: {status}"))
}

/// Reuse an immutable PPM within a run. Every session still loads its own client.
pub fn image(ctx: &Ctx, directory: &Path) -> Result<PathBuf> {
    let Some(cache) = &ctx.wallpapers else {
        let image = directory.join("desktop.ppm");
        generate(ctx, &image)?;

        return Ok(image);
    };

    let meta = fs::metadata(&ctx.exe).map_err(|e| e.to_string())?;
    let key = format!(
        "{}-{}-{}-{}-{}",
        meta.dev(),
        meta.ino(),
        meta.mtime_nsec(),
        meta.mtime(),
        ctx.size
    );
    fs::create_dir_all(cache).map_err(|e| e.to_string())?;
    let image = cache.join(format!("{key}.ppm"));

    if !image.exists() {
        let scratch = cache.join(format!("{key}.{}.tmp", std::process::id()));
        generate(ctx, &scratch)?;
        fs::rename(&scratch, &image).map_err(|e| e.to_string())?;
    }

    Ok(image)
}
