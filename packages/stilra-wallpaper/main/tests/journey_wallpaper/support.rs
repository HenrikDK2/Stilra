//! Shared steps and pixel probes of the cases in `main.rs`.

use std::{fs, path::Path};
use stilra_journey::{Control, Frame, Journey};

pub(super) const BLUE: [u8; 3] = [0x1e, 0x1e, 0x2e];
pub(super) const RED: [u8; 3] = [0xbe, 0x30, 0x24];
/// A 60 px outer gap leaves the wallpaper visible around the tiled window.
pub(super) const GAPS: &str = "gaps {\n outer = 60\n}\n";
pub(super) const INTERVAL_MS: u64 = 700;

pub(super) fn ppm(path: &Path, width: usize, height: usize, colors: &[[u8; 3]]) {
    let mut bytes = format!("P6\n{width} {height}\n255\n").into_bytes();

    for color in colors {
        bytes.extend(color);
    }

    fs::write(path, bytes).expect("write the image");
}

/// Three probe points in the 60 px outer gap, where the tiled window leaves the wallpaper bare
/// (the Python `desktop_color` probes under a terminal that is not tiled there).
pub(super) fn desktop_is(frame: &Frame, color: [u8; 3]) -> bool {
    let (width, height) = (frame.width, frame.height);

    [(20, 20), (width - 20, 20), (width - 20, height - 20)]
        .into_iter()
        .all(|(x, y)| frame.rgb(x, y) == color)
}

/// A folder of two 1x4 images and a config with the wallpaper block; returns its path.
pub(super) fn slideshow(
    journey: &Journey,
    duration: &str,
    interval_ms: u64,
) -> (std::path::PathBuf, std::path::PathBuf) {
    let folder = journey.home().join("slides");
    fs::create_dir_all(&folder).expect("create the folder");
    ppm(&folder.join("01.ppm"), 1, 4, &[BLUE, RED, RED, BLUE]);
    ppm(&folder.join("02.ppm"), 1, 4, &[RED, BLUE, BLUE, RED]);
    let config = journey.root().join("wallpaper.conf");
    fs::write(
        &config,
        format!(
            "wallpaper {{\npath = {}\nmode = fill\ninterval = {interval_ms}ms\n\
             order = sorted\ntransition = slide\nduration = {duration}\n}}\n",
            folder.display()
        ),
    )
    .expect("write the config");

    (folder, config)
}

/// A tiled client window: it makes the compositor present its first frame.
pub(super) fn window(journey: &mut Journey) {
    let client = journey.add_client();
    journey.client(client).create_window("terminal", 0x30_40_50);
    journey.until("the window to map", |j| j.windows().len() == 1);
}

/// The blurred picture the wallpaper client leaves for the lock screen.
pub(super) fn lock_preview(journey: &Journey) -> Option<Vec<u8>> {
    let entries = fs::read_dir(journey.root().join("runtime")).ok()?;

    entries.flatten().find_map(|entry| {
        let name = entry.file_name();
        name.to_str()?
            .starts_with("stilra-wallpaper-")
            .then(|| fs::read(entry.path().join("current")).ok())?
    })
}

pub(super) fn launch(journey: &mut Journey, config: &Path) -> usize {
    let config = config.to_str().expect("utf-8 path");

    journey.launch(
        env!("CARGO_BIN_EXE_stilra-wallpaper"),
        &["--config", config],
    )
}
