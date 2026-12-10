//! Files opens a file with its default application from a double-click, Enter and the
//! context menu's Open, and with another application chosen in the Open With submenu. The
//! applications are desktop entries whose handler records the path it was given.

use std::path::{Path, PathBuf};

use stilra_journey::files_a;
use stilra_journey::files_b::{settled, solid_png};
use stilra_journey::panel::{recording_handler, write, xdg};
use stilra_journey::{Clock, Control, Input, Journey, Meta, Options};

const OPEN_DEFAULT: Meta = Meta {
    name: "open_default",
    risk: "Double-click, Enter or the context menu's Open does not launch the default \
           application with the file, or Open With launches the wrong application",
    doc: "docs/behavior/behavior-files.md#application-launching-and-menus",
    paths: &[
        "packages/file-manager/files/src/app/open_with.rs",
        "packages/file-manager/files/src/app/menu",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/files_launch.py verify_default launch half (case files-launch)",
};

const BUTTON_RIGHT: u32 = 273;
const ROW: (f64, f64) = (600.0, 106.0);

/// Waits for the handler to record a path, returns it and clears the record.
fn recorded(journey: &mut Journey, opened: &Path, what: &str) -> String {
    journey.until(&format!("{what} to launch the application"), |_| {
        opened.exists()
    });
    let path = std::fs::read_to_string(opened).expect("recorded path");
    std::fs::remove_file(opened).expect("clear the record");

    path
}

/// Waits for one more `needle` line in the app log than there are now.
fn next_line(journey: &mut Journey, app: usize, needle: &str, before: usize) {
    journey.until(&format!("a new {needle:?} line"), |j| {
        count(j, app, needle) > before
    });
}

fn count(journey: &mut Journey, app: usize, needle: &str) -> usize {
    String::from_utf8_lossy(&journey.app(app).log_bytes())
        .matches(needle)
        .count()
}

fn right_click(journey: &mut Journey) {
    journey.input(Input::PointerTo { x: ROW.0, y: ROW.1 });
    journey.frames(1);

    for down in [true, false] {
        journey.input(Input::Button {
            code: BUTTON_RIGHT,
            down,
        });
    }
}

fn folder(journey: &Journey) -> PathBuf {
    journey.home().join("Pics")
}

#[test]
fn open_default() {
    stilra_journey::run(
        &OPEN_DEFAULT,
        Options::default(),
        |journey: &mut Journey| {
            let folder = folder(journey);
            std::fs::create_dir_all(&folder).expect("folder");
            let image = folder.join("A.png");
            std::fs::write(&image, solid_png(0xeb15a1)).expect("image");
            let opened = recording_handler(journey, "journey-open", "image/png");
            let alternate = journey.home().join("handlers/journey-alternate.opened");
            let handler = journey.home().join("handlers/journey-alternate.sh");
            write(
                &journey.home().join("handlers"),
                "journey-alternate.sh",
                "printf '%s' \"$1\" > \"$2.tmp\"; mv \"$2.tmp\" \"$2\"\n",
            );
            write(
                &xdg("XDG_DATA_HOME").join("applications"),
                "journey-alternate.desktop",
                &format!(
                    "[Desktop Entry]\nType=Application\nName=Journey Alternate\n\
                 Exec=sh \"{}\" %f \"{}\"\nMimeType=image/png;\n",
                    handler.display(),
                    alternate.display()
                ),
            );
            let app = files_a::launch(journey, env!("CARGO_BIN_EXE_files"), &folder, "");
            files_a::until_logged(journey, app, "files-idle");
            settled(journey);
            let want = image.to_str().expect("utf-8").to_owned();

            files_a::click(journey, ROW.0 as i32, ROW.1 as i32);
            files_a::click(journey, ROW.0 as i32, ROW.1 as i32);
            assert_eq!(recorded(journey, &opened, "a double-click"), want);

            journey.key("Home");
            journey.key("Return");
            assert_eq!(recorded(journey, &opened, "Enter"), want);

            right_click(journey);
            files_a::until_logged(journey, app, "files-menu-ready");
            settled(journey);
            files_a::click(journey, 700, 134);
            assert_eq!(recorded(journey, &opened, "the menu's Open"), want);
            settled(journey);

            let menus = count(journey, app, "files-menu-ready");
            right_click(journey);
            next_line(journey, app, "files-menu-ready", menus);
            settled(journey);
            files_a::click(journey, 680, 166);
            files_a::until_logged(journey, app, "child=true");
            settled(journey);
            files_a::click(journey, 1028, 198);
            assert_eq!(
                recorded(journey, &alternate, "Open With the other application"),
                want
            );
            assert!(
                !opened.exists(),
                "Open With launched the default application too"
            );
            settled(journey);

            let menus = count(journey, app, "files-menu-ready");
            right_click(journey);
            next_line(journey, app, "files-menu-ready", menus);
            settled(journey);
            files_a::click(journey, 680, 166);
            files_a::until_logged(journey, app, "child=true");
            settled(journey);
            let menus = count(journey, app, "files-menu-ready");
            files_a::click(journey, 1030, 238);
            next_line(journey, app, "files-menu-ready", menus);
            settled(journey);
            // The chooser lists every installed application; the toggle makes the pick the default.
            files_a::click(journey, 900, 166);
            journey.text("journey alternate");
            settled(journey);
            files_a::click(journey, 700, 198);
            assert_eq!(
                recorded(journey, &alternate, "the chosen application"),
                want
            );
            let mimeapps = xdg("XDG_CONFIG_HOME").join("mimeapps.list");
            journey.until("mimeapps.list to name the new default", |_| {
                std::fs::read_to_string(&mimeapps)
                    .is_ok_and(|text| text.contains("image/png=journey-alternate.desktop;"))
            });
            assert!(!opened.exists(), "the chooser launched the old default too");
        },
    );
}

stilra_journey::catalog!(OPEN_DEFAULT);
