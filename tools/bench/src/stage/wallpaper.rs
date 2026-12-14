//! Wallpaper images and slides shared across private benchmark sessions.

use super::Ctx;
use crate::common::Result;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{fs, io};

const SEED: u32 = 29;

fn render(
    ctx: &Ctx,
    bench: &Path,
    seed: u32,
    target: &Path,
    spawn_error: impl FnOnce(io::Error) -> String,
) -> Result<()> {
    let status = Command::new(bench)
        .args(["wallpaper", &ctx.size, &seed.to_string()])
        .arg(target)
        .status()
        .map_err(spawn_error)?;

    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("wm-bench wallpaper failed: {status}"))
}

fn generate(ctx: &Ctx, target: &Path) -> Result<()> {
    render(ctx, &ctx.exe, SEED, target, |error| {
        format!("{}: {error}", ctx.exe.display())
    })
}

/// The two slides used by transition and idle workloads, in their original order.
/// Callers retain the diagnostic policy for a failed generator spawn.
pub fn slides(
    ctx: &Ctx,
    bench: &Path,
    folder: &Path,
    spawn_error: impl Fn(io::Error) -> String,
) -> Result<()> {
    fs::create_dir(folder).map_err(|error| error.to_string())?;

    for index in 0..2 {
        let image = folder.join(format!("{index}.ppm"));

        if ctx.var("WM_BENCH_WALLPAPER") == Some("synthetic-solid") {
            let mut data = b"P6\n1 1\n255\n".to_vec();
            data.extend([(index * 140) as u8, 50, 80]);
            fs::write(&image, data).map_err(|error| error.to_string())?;
        } else {
            render(ctx, bench, SEED + index, &image, &spawn_error)?;
        }
    }

    Ok(())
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

#[cfg(test)]
mod tests;
