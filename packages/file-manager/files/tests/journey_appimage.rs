//! Embedded AppImage icons for every archive layout people download, in Grid and List.

use stilra_journey::appsmisc::{LAYOUTS, appimages};
use stilra_journey::{Clock, Control, Frame, Journey, Meta, Options, Pixels, frame};

const APPIMAGE_ICONS: Meta = Meta {
    name: "appimage_icons",
    risk: "an AppImage shows a generic icon instead of its own for a gzip, xz, zstd, lz4 or \
           DwarFS image, a root icon key, a symlink chain or absolute link, a pixmaps-only or \
           40000-file image, or an image that was never made executable",
    doc: "docs/behavior/behavior-files.md#program-icons",
    paths: &["packages/file-manager/files/src/app", "libs/toolkit/image"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/files_appimage_icons.py (case files-appimage-icons)",
};

/// An icon is a solid block of its colour, far longer than any glyph stroke.
const RUN: usize = 8;

fn missing(frame: &Frame) -> Vec<&'static str> {
    let area = [0, 0, frame.width as i32, frame.height as i32];

    LAYOUTS
        .iter()
        .filter(|(_, color)| frame.rows_with_run(area, frame::rgb(*color), 3, RUN).len() < 4)
        .map(|(name, _)| *name)
        .collect()
}

#[test]
fn appimage_icons() {
    stilra_journey::run(
        &APPIMAGE_ICONS,
        Options::default(),
        |journey: &mut Journey| {
            let home = journey.home();
            let folder = home.join("appimages");
            let scratch = home.join("scratch");
            appimages(&folder, &scratch);
            std::fs::remove_dir_all(&scratch).expect("scratch");
            let config = home.join("files-journey.conf");
            std::fs::write(
                &config,
                "files {\n folders-first = yes\n}\nanimations = off\n",
            )
            .expect("config");
            let (config, folder) = (
                config.to_str().expect("utf-8"),
                folder.to_str().expect("utf-8"),
            );
            journey.launch(env!("CARGO_BIN_EXE_files"), &["--config", config, folder]);
            journey.until("Files to map its window", |j| {
                j.windows()
                    .iter()
                    .any(|w| w.app_id.as_deref() == Some("files"))
            });

            for (view, label) in [("Ctrl+2", "Grid"), ("Ctrl+1", "List")] {
                journey.key(view);
                let shown = journey
                    .until_frame(&format!("{label} to draw every AppImage icon"), |f| {
                        missing(f).is_empty()
                    });
                assert!(missing(&shown).is_empty(), "{label}: {:?}", missing(&shown));
            }
        },
    );
}

stilra_journey::catalog!(APPIMAGE_ICONS);
