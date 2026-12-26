//! `shot(name)`: a PNG of the current frame, written on demand into the untracked
//! build directory (`<target>/journey-shots/<case>/<name>.png`), never into git.

use crate::frame::Frame;
use std::path::{Path, PathBuf};

/// The cargo target directory: `CARGO_TARGET_DIR`, else three levels above the
/// test executable (`<target>/<profile>/deps/<binary>`).
pub(crate) fn target_dir(exe: &Path) -> PathBuf {
    if let Some(dir) = std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from)
        && dir.is_absolute()
    {
        return dir;
    }

    exe.ancestors()
        .nth(3)
        .map_or_else(std::env::temp_dir, Path::to_path_buf)
}

/// Writes `frame` as `<target>/journey-shots/<case>/<name>.png`; returns the path.
pub(crate) fn write(case: &str, name: &str, frame: &Frame) -> PathBuf {
    let exe = std::env::current_exe().expect("test executable path");
    let dir = target_dir(&exe).join("journey-shots").join(case);
    std::fs::create_dir_all(&dir).expect("create the shot directory");
    let path = dir.join(format!("{name}.png"));
    let image = stilra_image_api::Image {
        width: frame.width,
        height: frame.height,
        pixels: frame
            .bgra
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[blue, green, red, _]| u32::from_le_bytes([blue, green, red, 0xff]))
            .collect(),
    };

    // The case waits for the encoder: the default level takes several times as long.
    let encoder = stilra_image_encode::Png::with_level(stilra_image_encode::Level::Fast);
    let png = encoder.write(&image).expect("encode the shot");
    std::fs::write(&path, png).expect("write the shot");

    path
}
