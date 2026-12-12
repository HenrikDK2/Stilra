//! Files opens a file with its default application from a double-click, Enter and the
//! context menu's Open, and with another application chosen in the Open With submenu. The
//! applications are desktop entries whose handler records the path it was given.

use std::path::{Path, PathBuf};

use stilra_journey::files_a;
use stilra_journey::files_b::{settled, solid_png};
use stilra_journey::panel::{recording_handler, write, xdg};
use stilra_journey::{Clock, Control, Frame, Input, Journey, Meta, Options, frame};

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
    replaces: "python journey files_launch.py verify_default launch half (case files-launch)",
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

// A configure event can precede the first popup buffer by several unchanged frames.
fn context_menu(journey: &mut Journey, app: usize) -> Frame {
    let before = journey.frame();
    let menus = count(journey, app, "files-menu-ready");
    journey.input(Input::PointerTo { x: ROW.0, y: ROW.1 });
    journey.frames(1);

    for down in [true, false] {
        journey.input(Input::Button {
            code: BUTTON_RIGHT,
            down,
        });
    }

    next_line(journey, app, "files-menu-ready", menus);
    journey.until_frame("Open and Open With rows to appear", |now| {
        frame::max_difference(&before, now, [615, 128, 200, 46]) > 20
    });
    settled(journey);
    before
}

fn open_with(journey: &mut Journey, app: usize) -> Frame {
    // The parent already shows the default. The child lists the alternate and Other application.
    let before = context_menu(journey, app);
    let children = count(journey, app, "child=true");
    files_a::click(journey, 680, 166);
    next_line(journey, app, "child=true", children);
    journey.until_frame("Open With application rows to appear", |now| {
        frame::max_difference(&before, now, [944, 170, 190, 64]) > 20
    });
    settled(journey);
    before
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

            context_menu(journey, app);
            files_a::click(journey, 700, 134);
            assert_eq!(recorded(journey, &opened, "the menu's Open"), want);
            settled(journey);

            open_with(journey, app);
            files_a::click(journey, 1028, 166);
            assert_eq!(
                recorded(journey, &alternate, "Open With the other application"),
                want
            );
            assert!(
                !opened.exists(),
                "Open With launched the default application too"
            );
            settled(journey);

            let folder_frame = open_with(journey, app);
            let menu_frame = journey.frame();
            let menus = count(journey, app, "files-menu-ready");
            files_a::click(journey, 1030, 206);
            next_line(journey, app, "files-menu-ready", menus);
            journey.until_frame("the chooser to replace the context menu", |now| {
                let field = [620, 118, 210, 26];
                frame::max_difference(&folder_frame, now, field) > 20
                    && frame::max_difference(&menu_frame, now, field) > 20
            });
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

const OPEN_ASSOCIATED: Meta = Meta {
    name: "open_associated",
    risk: "Open shows the chooser despite an available MIME handler or persists an inferred default",
    paths: &[
        "packages/file-manager/files/src/app/open_with.rs",
        "packages/file-manager/files-ops/src/apps.rs",
        "libs/services/desktop/src/associations.rs",
    ],
    replaces: "",
    ..OPEN_DEFAULT
};

#[test]
fn open_associated() {
    stilra_journey::run(
        &OPEN_ASSOCIATED,
        Options::default(),
        |journey: &mut Journey| {
            let folder = folder(journey);
            let document = write(&folder, "with spaces.pdf", "%PDF-1.7\n");
            let data = xdg("XDG_DATA_HOME");
            write(&data.join("mime"), "globs2", "100:application/pdf:*.pdf\n");
            let opened = journey.home().join("opened");
            let handler = stilra_journey::lockgreet::executable(
                &journey.home().join("record"),
                "#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"$HOME/opened\"\n",
            );
            write(
                &data.join("applications"),
                "reader.desktop",
                &format!(
                    "[Desktop Entry]\nType=Application\nName=Reader\nExec=\"{}\" %U\nMimeType=application/pdf;\n",
                    handler.display()
                ),
            );
            let config = xdg("XDG_CONFIG_HOME").join("mimeapps.list");
            let before = std::fs::read(&config).ok();
            // A system association cannot remove the user's own reader.
            let system = journey.home().join("system");
            write(
                &system.join("applications"),
                "mimeapps.list",
                "[Removed Associations]\napplication/pdf=reader.desktop;\n",
            );
            let private = system.to_str().unwrap();
            let app = journey.launch_env(
                env!("CARGO_BIN_EXE_files"),
                &[folder.to_str().unwrap()],
                &[
                    ("WM_FILES_TRACE", "1"),
                    ("WM_TEST_ANIMATIONS", "off"),
                    ("XDG_CONFIG_DIRS", private),
                    ("XDG_DATA_DIRS", private),
                ],
            );
            journey.until("Files window", |j| {
                j.windows()
                    .iter()
                    .any(|w| w.app_id.as_deref() == Some("files"))
            });
            files_a::until_logged(journey, app, "files-idle");
            settled(journey);
            journey.key("Home");
            journey.key("Return");
            journey.until("associated reader to receive a URI", |_| opened.exists());
            settled(journey);
            assert_eq!(
                std::fs::read_to_string(opened).unwrap(),
                format!("{}\n", stilra_os::file_uri::encode(&document))
            );
            assert_eq!(std::fs::read(config).ok(), before);
        },
    );
}

const OPEN_LITERAL: Meta = Meta {
    name: "open_with_literal_percent",
    risk: "An escaped date format hides a document argument or drops an explicit empty option",
    paths: &[
        "libs/services/desktop/src/exec.rs",
        "packages/file-manager/files/src/app/open_with.rs",
    ],
    replaces: "",
    ..OPEN_DEFAULT
};

#[test]
fn open_with_literal_percent() {
    stilra_journey::run(
        &OPEN_LITERAL,
        Options::default(),
        |journey: &mut Journey| {
            let folder = folder(journey);
            let document = write(&folder, "with spaces.pdf", "%PDF-1.7\n");
            let data = xdg("XDG_DATA_HOME");
            write(&data.join("mime"), "globs2", "100:application/pdf:*.pdf\n");
            let handler = stilra_journey::lockgreet::executable(
                &journey.home().join("record"),
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$HOME/temp\"; mv \"$HOME/temp\" \"$HOME/opened\"\n",
            );
            write(
                &data.join("applications"),
                "reader.desktop",
                &format!(
                    "[Desktop Entry]\nType=Application\nName=Reader\nExec=\"{}\" --date=%%F --prefix \"\"\nMimeType=application/pdf;\n",
                    handler.display()
                ),
            );
            write(
                &xdg("XDG_CONFIG_HOME"),
                "mimeapps.list",
                "[Default Applications]\napplication/pdf=reader.desktop;\n",
            );

            let app = files_a::launch(journey, env!("CARGO_BIN_EXE_files"), &folder, "");
            files_a::listed(journey, app, &folder, 1);
            journey.key("Home");
            journey.key("Return");
            let args = recorded(journey, &journey.home().join("opened"), "Enter");
            assert_eq!(
                args,
                format!("--date=%F\n--prefix\n\n{}\n", document.display())
            );
        },
    );
}

stilra_journey::catalog!(OPEN_DEFAULT, OPEN_ASSOCIATED, OPEN_LITERAL);
