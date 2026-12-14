//! Seek corrects a typo to the app it meant and draws its absolute icon, paints an
//! image result with its aspect ratio, and opens it with the user's default app.

use stilra_journey::panel::{
    card_pixel, card_point, mark, open_seek, png, recording_handler, write, xdg,
};

use stilra_journey::{BUTTON_LEFT, Clock, Control, Frame, Input, Journey, Meta, Options};

const SEEK_LAUNCH_PATHS: Meta = Meta {
    name: "seek_launch_paths",
    risk: "Seek does not correct a typed typo to the app, draws the entry's absolute icon \
           wrong, opens an app folder in an editor, stretches an image result, or opens it with something but the default app",
    doc: "docs/usage/capture.md#seek",
    paths: &["packages/launcher/stilra-seek", "libs/services/desktop"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey seek.py launch_paths (typo + icon, artwork + default app)",
};

const SEEK_EXE: &str = env!("CARGO_BIN_EXE_stilra-seek");
const SHADE: [u8; 3] = [243, 29, 217];
const RED: [u8; 3] = [242, 25, 30];
const BLUE: [u8; 3] = [19, 76, 240];

fn near(left: [u8; 3], right: [u8; 3]) -> bool {
    stilra_journey::frame::distance(left, right) <= 6
}

fn at(frame: &Frame, x: i32, y: i32) -> [u8; 3] {
    card_pixel(frame, (x, y))
}

#[test]
fn seek_launch_paths() {
    stilra_journey::run(
        &SEEK_LAUNCH_PATHS,
        Options::default(),
        |journey: &mut Journey| {
            let home = journey.home();
            let pictures = home.join("Seek images");
            std::fs::create_dir_all(&pictures).unwrap();
            let photo = pictures.join("Quasar photo.png");
            let icon = pictures.join("App mark.png");
            png(&photo, 32, 12, &[RED, BLUE]);
            png(&icon, 16, 16, &[SHADE]);
            write(&pictures, "Quasar photo notes.txt", "Second result.\n");
            write(
                &xdg("XDG_DATA_HOME").join("mime"),
                "globs2",
                "50:image/png:*.png\n",
            );

            let launched = home.join("launched");
            write(
                &xdg("XDG_DATA_HOME").join("applications"),
                "000-seek-journey-app.desktop",
                &format!(
                    "[Desktop Entry]\nType=Application\nName=Firefox\nIcon={}\n\
                 Exec=sh -c \"echo app > '{}'\"\n",
                    icon.display(),
                    launched.display()
                ),
            );
            check_app_folder(journey);
            let opened = recording_handler(journey, "image", "image/png");

            // A typo reaches the app, whose absolute icon is drawn in the row.
            let seek = open_seek(journey, SEEK_EXE);
            journey.text("friefox");
            journey.until_frame("Firefox, with its icon, for `friefox`", |f| {
                mark(f, 0) && near(at(f, 38, 98), SHADE)
            });
            journey.key("Return");
            assert!(journey.until_exit(seek));
            journey.until("the app entry to run", |_| launched.exists());

            // An image result keeps its aspect ratio; clicking it opens the default app.
            let seek = open_seek(journey, SEEK_EXE);
            journey.text("quasar photo.png");
            let frame = journey.until_frame("the photo artwork", |f| {
                mark(f, 0)
                    && near(at(f, 28, 98), RED)
                    && near(at(f, 47, 98), BLUE)
                    && !near(at(f, 28, 86), RED)
                    && !near(at(f, 47, 110), BLUE)
            });
            let (x, y) = card_point(&frame, (460, 98));
            let before_hover = at(&frame, 450, 98);
            journey.input(Input::PointerTo {
                x: f64::from(x),
                y: f64::from(y),
            });
            journey.until_frame("the row to show its hover", |f| {
                at(f, 450, 98) != before_hover
            });
            journey.input(Input::Button {
                code: BUTTON_LEFT,
                down: true,
            });
            journey.input(Input::Button {
                code: BUTTON_LEFT,
                down: false,
            });
            assert!(journey.until_exit(seek));
            journey.until("the default image app to run", |_| opened.exists());
            assert_eq!(
                std::fs::read_to_string(&opened).unwrap(),
                photo.to_string_lossy(),
                "the click opens the photo with its default app"
            );

            std::fs::remove_file(&opened).unwrap();
            check_long_typos(journey, &icon);
            journey.until("the corrected photo path to reach the handler", |_| {
                opened.exists()
            });
            assert_eq!(
                std::fs::read_to_string(opened).unwrap(),
                photo.to_string_lossy()
            );
        },
    );
}

// Without a configured directory default, prefer a file manager over an editor.
fn check_app_folder(journey: &mut Journey) {
    let applications = xdg("XDG_DATA_HOME").join("applications");
    let opened = recording_handler(journey, "folder", "inode/directory");
    let entry = applications.join("folder.desktop");
    let text = std::fs::read_to_string(&entry).unwrap();
    // Unconfigured fallback candidates must be visible, unlike an explicit default.
    std::fs::write(
        &entry,
        text.replace(
            "NoDisplay=true",
            "NoDisplay=false\nCategories=System;FileManager;",
        ),
    )
    .unwrap();
    write(
        &applications,
        "editor.desktop",
        "[Desktop Entry]\nType=Application\nName=AAA Editor\nExec=false %f\nMimeType=inode/directory;\nCategories=TextEditor;\n",
    );
    write(
        &xdg("XDG_CONFIG_HOME"),
        "mimeapps.list",
        "[Default Applications]\n",
    );

    let seek = open_seek(journey, SEEK_EXE);
    journey.text("firefox");
    journey.until_frame("Firefox selected", |f| {
        mark(f, 0) && near(at(f, 38, 98), SHADE)
    });
    journey.key("Ctrl+Return");
    assert!(journey.until_exit(seek));
    journey.until("the file manager to receive the app folder", |_| {
        opened.exists()
    });
    assert_eq!(
        std::fs::read_to_string(opened).unwrap(),
        applications.to_string_lossy()
    );
}

// Enter verifies that an earlier partial query did not leave a stale row.
fn check_long_typos(journey: &mut Journey, icon: &std::path::Path) {
    // A swap and a missing letter still find a long application name.
    write(
        &xdg("XDG_DATA_HOME").join("applications"),
        "mail.desktop",
        &format!(
            "[Desktop Entry]\nType=Application\nName=Thunderbird\nIcon={}\nExec=true\n",
            icon.display()
        ),
    );
    let seek = open_seek(journey, SEEK_EXE);
    journey.text("thnudrbird");
    journey.until_frame("Thunderbird for two edits", |f| {
        mark(f, 0) && near(at(f, 38, 98), SHADE)
    });
    journey.key("Return");
    assert!(journey.until_exit(seek));

    let seek = open_seek(journey, SEEK_EXE);
    journey.text("quasar phtoo.png");
    journey.until_frame("a transposition before the extension", |f| {
        mark(f, 0) && near(at(f, 28, 98), RED) && near(at(f, 47, 98), BLUE)
    });
    journey.key("Return");
    assert!(journey.until_exit(seek));
}

stilra_journey::catalog!(SEEK_LAUNCH_PATHS);
