//! Files Compress: the context menu opens the dialog, Create archives the clicked row or
//! the selection under the right name and format, a taken name is never overwritten,
//! and Escape creates nothing. The archiver is a stand-in that records its command line
//! into the archive file, so the case proves what Files asks bsdtar for.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use stilra_journey::files_b::settled;
use stilra_journey::frame::Pixels;
use stilra_journey::{BUTTON_LEFT, Clock, Control, Frame, Input, Journey, Meta, Options, frame};

const COMPRESS_MENU: Meta = Meta {
    name: "compress_menu",
    risk: "Compress archives the wrong rows (folder, selection, lone file), names the archive \
           wrongly or overwrites a taken name, ignores the chosen suffix, or Escape in the \
           dialog still creates an archive",
    doc: "docs/usage/files.md#opening-files",
    paths: &[
        "packages/file-manager/files/src/app/ops_ui",
        "packages/file-manager/files-ops/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey files_compress.py exercise up to the archive checks (case \
               files-compress; the easing half is not ported, see the commit body)",
};

const BUTTON_RIGHT: u32 = 273;
/// The window body right of the sidebar and below the header, in a 1280x800 output.
const BODY: [i32; 4] = [242, 54, 1038, 714];
/// Row centres of the first three rows (list view, scale 1) and a column inside them.
const ROW_X: f64 = 600.0;
const ROW_Y: [f64; 3] = [106.0, 148.0, 190.0];

/// Writes the archiver's argv, one per line, into the file named after `-f`.
const ARCHIVER: &str = "#!/bin/sh\nwhile [ \"$1\" != -f ]; do shift; done\nout=$2\n\
                        printf '%s\\n' \"$@\" > \"$out\"\n";

/// Moves the pointer to `y` in the row column and presses `button` (events stay in order).
fn click(journey: &mut Journey, y: f64, button: u32) {
    journey.input(Input::PointerTo { x: ROW_X, y });
    journey.input(Input::Button {
        code: button,
        down: true,
    });
    journey.input(Input::Button {
        code: button,
        down: false,
    });
}

/// Opens the context menu on the row and activates Compress, then Create.
fn compress_row(journey: &mut Journey, row: usize) {
    open_dialog(journey, row);
    journey.key("Return");
}

/// Waits for a frame that differs from `before` anywhere in the window body.
fn redraw(journey: &mut Journey, what: &str, before: &Frame) -> Frame {
    journey.until_frame(what, |frame| {
        frame::max_difference(before, frame, BODY) > 20
    })
}

/// The first row is a local folder, the second is a regular file.
fn open_dialog(journey: &mut Journey, row: usize) {
    journey.input(Input::PointerTo {
        x: ROW_X,
        y: ROW_Y[row],
    });
    let plain = journey.frame();
    journey.input(Input::Button {
        code: BUTTON_RIGHT,
        down: true,
    });
    journey.input(Input::Button {
        code: BUTTON_RIGHT,
        down: false,
    });
    redraw(journey, "the context menu to open", &plain);
    settled(journey);

    // From Trash, move past Properties and the folder-only sharing action.
    journey.key("End");
    journey.key("Up");
    journey.key("Up");
    if row == 0 {
        journey.key("Up");
    }

    journey.key("Return");
    // A final popup hover frame can arrive before the modal owns the keyboard.
    // Wait for the leading solid inset of the enabled Compress button.
    journey.until_frame("the Compress dialog to open", |frame| {
        frame.uniform([858, 518, 8, 8], frame::rgb(0xf5a524), 8)
    });
}

/// Waits for `name` in `folder` and returns the archiver's recorded arguments.
fn created(journey: &mut Journey, folder: &Path, name: &str) -> Vec<String> {
    let path = folder.join(name);
    let present = format!("{name} to be created, folder holds {:?}", listing(folder));
    journey.until(&present, |_| path.exists());
    settled(journey);
    let text = std::fs::read_to_string(&path).expect("archive file");

    text.lines().map(str::to_owned).collect()
}

/// The members the archiver was told to pack: everything after `--`.
fn members(arguments: &[String]) -> Vec<&str> {
    let at = arguments
        .iter()
        .position(|a| a == "--")
        .expect("-- before members");

    arguments[at + 1..].iter().map(String::as_str).collect()
}

fn listing(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<_> = std::fs::read_dir(folder)
        .expect("folder")
        .map(|entry| entry.expect("entry").path())
        .collect();
    found.sort();

    found
}

#[test]
fn compress_menu() {
    stilra_journey::run(
        &COMPRESS_MENU,
        Options::default(),
        |journey: &mut Journey| {
            let home = journey.home();
            let folder = home.join("Compress");
            std::fs::create_dir_all(folder.join("d")).expect("folder");
            std::fs::write(folder.join("d/inner.txt"), "inner\n").expect("file");
            std::fs::write(folder.join("a.txt"), "a\n").expect("file");
            std::fs::write(folder.join("b.txt"), "b\n").expect("file");
            let archiver = home.join("archiver.sh");
            std::fs::write(&archiver, ARCHIVER).expect("archiver");
            std::fs::set_permissions(&archiver, std::fs::Permissions::from_mode(0o755))
                .expect("mode");
            let config = home.join("files-journey.conf");
            let text = format!(
                "files {{\n folders-first = yes\n archiver = {}\n}}\nanimations = off\n",
                archiver.display()
            );
            std::fs::write(&config, text).expect("config");
            let (config, dir) = (
                config.to_str().expect("utf-8"),
                folder.to_str().expect("utf-8"),
            );
            journey.launch(env!("CARGO_BIN_EXE_files"), &["--config", config, dir]);
            journey.until("Files to map its window", |j| {
                j.windows()
                    .iter()
                    .any(|w| w.app_id.as_deref() == Some("files"))
            });
            settled(journey);

            // A folder: its row is archived, named after it.
            compress_row(journey, 0);
            let zip = created(journey, &folder, "d.zip");
            assert_eq!(members(&zip), ["./d"], "folder archive members");
            assert!(
                zip.contains(&"-C".to_owned()) && zip.contains(&dir.to_owned()),
                "{zip:?}"
            );

            // A selection of folder and file: both, named after the folder they live in.
            click(journey, ROW_Y[0], BUTTON_LEFT);
            journey.key("Shift+Down");
            compress_row(journey, 1);
            let both = created(journey, &folder, "Compress.zip");
            assert_eq!(
                members(&both),
                ["./d", "./a.txt"],
                "selection archive members"
            );

            // One file.
            click(journey, ROW_Y[1], BUTTON_LEFT);
            compress_row(journey, 1);
            let one = created(journey, &folder, "a.zip");
            assert_eq!(members(&one), ["./a.txt"], "file archive members");

            // Escape in the dialog creates nothing, so the name it would have taken is still
            // free: the next real archive of the folder gets "d (2)", not "d (3)", and the
            // taken "d.zip" is left untouched.
            let before = std::fs::read(folder.join("d.zip")).expect("d.zip");
            open_dialog(journey, 0);
            journey.key("Escape");
            settled(journey);
            compress_row(journey, 0);
            let second = created(journey, &folder, "d (2).zip");
            assert_eq!(members(&second), ["./d"]);
            assert_eq!(std::fs::read(folder.join("d.zip")).expect("d.zip"), before);

            // Another suffix from the dropdown: Tab to it, open, step to tar.gz, accept.
            open_dialog(journey, 1);
            journey.key("Tab");
            journey.key("Down");
            journey.key("Down");
            journey.key("Return");
            journey.key("Return");
            let gz = created(journey, &folder, "a.tar.gz");
            assert!(
                gz.iter().any(|a| a.ends_with(".archive.part.tar.gz")),
                "tar.gz asks the archiver for a tar.gz file: {gz:?}"
            );
            // Every archive job is done by now: the cancelled dialog left no extra one behind.
            assert!(
                !folder.join("d (3).zip").exists(),
                "cancelled dialog created an archive"
            );
        },
    );
}

const COMPRESS_ENCRYPTED: Meta = Meta {
    name: "compress_encrypted",
    risk: "Compress publishes a plain ZIP when passwords differ or sends the password to a configured wrapper",
    doc: "docs/usage/files.md#archives",
    paths: &[
        "packages/file-manager/files/src/app/ops_ui/compress",
        "packages/file-manager/files-ops/src/compress",
        "libs/platform/sys/src/process_output.rs",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "new coverage for encrypted ZIP creation",
};

#[test]
fn compress_encrypted() {
    stilra_journey::run(&COMPRESS_ENCRYPTED, Options::default(), |journey| {
        let home = journey.home();
        let folder = home.join("Compress");
        std::fs::create_dir_all(folder.join("d")).unwrap();
        std::fs::write(folder.join("d/inner.txt"), "private entry").unwrap();
        // This stand-in records its argv as plain text. Encryption must use
        // the system bsdtar without handing a credential to this script.
        let archiver = home.join("archiver.sh");
        std::fs::write(&archiver, ARCHIVER).unwrap();
        std::fs::set_permissions(&archiver, std::fs::Permissions::from_mode(0o755)).unwrap();
        let config = home.join("files-journey.conf");
        std::fs::write(
            &config,
            format!(
                "files {{\n archiver = {}\n}}\nanimations = off\n",
                archiver.display()
            ),
        )
        .unwrap();
        journey.launch(
            env!("CARGO_BIN_EXE_files"),
            &[
                "--config",
                config.to_str().unwrap(),
                folder.to_str().unwrap(),
            ],
        );
        journey.until("Files window", |j| {
            j.windows()
                .iter()
                .any(|w| w.app_id.as_deref() == Some("files"))
        });
        settled(journey);
        open_dialog(journey, 0);
        journey.key("Tab");
        journey.key("Tab");
        journey.key("space");
        journey.text("strawberry");
        journey.key("Tab");
        journey.text("strawberrz");
        journey.key("Return");
        // Wait for the app to paint all ten masked dots in each field.
        // Match their solid centers, avoiding anti-aliased edges and the caret.
        let masked = |frame: &Frame| {
            [558, 780].into_iter().all(|x| {
                (0..10)
                    .all(|slot| frame.uniform([x + slot * 14, 483, 4, 4], frame::rgb(0xeceef2), 8))
            })
        };
        journey.until_frame("two masked values and an invalid confirmation", |frame| {
            masked(frame) && frame.count([774, 469, 194, 1], frame::rgb(0xff6b5e), 12) == 194
        });
        journey.shot("mismatch");
        let archive = folder.join("d.zip");
        assert!(!archive.exists());
        journey.key("BackSpace");
        journey.text("y");
        journey.until_frame("matching passwords enable Compress", |frame| {
            masked(frame) && frame.mean([860, 562, 12, 12])[0] > 170.0
        });
        journey.shot("confirmed");
        journey.key("Return");
        journey.until("protected archive", |_| archive.exists());
        let bytes = std::fs::read(archive).unwrap();
        assert!(bytes.starts_with(b"PK\x03\x04"));
        assert!(
            bytes
                .windows(5)
                .any(|field| field == b"\x01\x99\x07\0\x02" || field == b"\x01\x99\x07\0\x01")
        );
        assert!(
            !std::fs::read_to_string(&config)
                .unwrap()
                .contains("strawberry")
        );
    });
}

stilra_journey::catalog!(COMPRESS_MENU, COMPRESS_ENCRYPTED);
