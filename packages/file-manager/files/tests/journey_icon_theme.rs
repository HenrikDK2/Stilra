//! The first Files frame already draws the installed icon theme, never the built-in glyphs.
use stilra_journey::{
    Clock, Control, Journey, Meta, Options, Pixels, files_a, files_b, frame, panel::xdg,
};

const FIRST_FRAME: Meta = Meta {
    name: "first_frame_icon_theme",
    risk: "Files presents its first frame with built-in glyphs and swaps in the installed icon \
           theme a moment later",
    doc: "docs/usage/files.md#launch-and-picker",
    paths: &[
        "packages/file-manager/files/src/app/services",
        "packages/file-manager/files-ops/src/loader.rs",
        "libs/toolkit/icons/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

const FOLDER: u32 = 0xe0206a;
const DOCUMENT: u32 = 0x20c0a0;
const THEME: &str = "[Icon Theme]\nName=Papirus-Dark\nDirectories=24x24/places,24x24/mimetypes\n\n\
                     [24x24/places]\nSize=24\nContext=Places\nType=Fixed\n\n\
                     [24x24/mimetypes]\nSize=24\nContext=MimeTypes\nType=Fixed\n";

fn install_theme() {
    let root = xdg("XDG_DATA_HOME").join("icons/Papirus-Dark");
    std::fs::create_dir_all(root.join("24x24/places")).unwrap();
    std::fs::create_dir_all(root.join("24x24/mimetypes")).unwrap();
    std::fs::write(root.join("index.theme"), THEME).unwrap();

    for name in ["folder", "user-home"] {
        let path = root.join(format!("24x24/places/{name}.png"));
        std::fs::write(path, files_b::solid_png(FOLDER)).unwrap();
    }

    for name in ["text-x-generic", "text-plain"] {
        let path = root.join(format!("24x24/mimetypes/{name}.png"));
        std::fs::write(path, files_b::solid_png(DOCUMENT)).unwrap();
    }
}

/// Which of the first-frame icon colours `frame` shows: (folders, documents).
fn colors(frame: &stilra_journey::Frame) -> (bool, bool) {
    let area = [0, 0, frame.width as i32, frame.height as i32];
    let shows = |color| {
        !frame
            .rows_with_run(area, frame::rgb(color), 3, 8)
            .is_empty()
    };

    (shows(FOLDER), shows(DOCUMENT))
}

/// Launches Files on a folder of one directory and one text file with `settings`, and
/// checks that everything the first frame needs from the theme arrived before it.
fn first_frame(journey: &mut Journey, settings: &str, ready: &[&str]) {
    install_theme();
    let folder = journey.home().join("Projects");
    std::fs::create_dir_all(folder.join("docs")).unwrap();
    std::fs::write(folder.join("note.txt"), b"x").unwrap();
    let blank = journey.frame();
    let app = files_a::launch(journey, env!("CARGO_BIN_EXE_files"), &folder, settings);
    let first = journey.until_frame("the first Files frame", |now| {
        frame::changed(&blank, now, 8).is_some_and(|area| area[2] > 400 && area[3] > 400)
    });
    journey.shot_frame("first-frame", &first);
    assert_eq!(colors(&first), (true, true), "first frame icons");
    let log = String::from_utf8_lossy(&journey.app(app).log_bytes()).into_owned();
    let position = |line: &str| {
        let found = log.lines().position(|entry| entry.starts_with(line));
        found.unwrap_or(usize::MAX)
    };

    for line in ready {
        assert!(
            position(line) < position("files-frame"),
            "{line} came after the first frame:\n{log}"
        );
    }
}

#[test]
fn first_frame_icon_theme() {
    stilra_journey::run(&FIRST_FRAME, Options::default(), |journey: &mut Journey| {
        first_frame(journey, "", &["files-symbols-ready", "files-types-ready"]);
    });
}

const GRID: Meta = Meta {
    name: "first_frame_icon_theme_grid",
    ..FIRST_FRAME
};

#[test]
fn first_frame_icon_theme_grid() {
    stilra_journey::run(&GRID, Options::default(), |journey: &mut Journey| {
        let ready = [
            "files-symbols-ready",
            "files-tile-symbols-ready",
            "files-types-ready",
        ];
        first_frame(journey, "files {\n view = grid\n}\n", &ready);
    });
}

stilra_journey::catalog!(FIRST_FRAME, GRID);
