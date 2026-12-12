//! Archives in Files with the real `bsdtar`: Enter extracts a valid archive next to it,
//! an archive with a damaged payload reports an error instead of passing silently, and
//! a running compression shows the progress pill until its archive lands.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use stilra_journey::appsmisc::rows::{BODY, BUTTON_RIGHT, ROW_Y, click, compress_dialog};
use stilra_journey::files_b::settled;
use stilra_journey::{BUTTON_LEFT, Clock, Control, Input, Journey, Meta, Options, Pixels, frame};

const EXTRACT: Meta = Meta {
    name: "archive_extract",
    risk: "Enter on a zip extracts nothing, the wrong members or into another folder, or an \
           archive with a damaged payload extracts without any error shown, or trashing the \
           archive loses the original or cannot be undone with its extraction",
    doc: "docs/behavior/behavior-files.md#application-launching-and-menus",
    paths: &[
        "packages/file-manager/files/src/app",
        "packages/file-manager/files-ops/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey files_cases.py archives (case files-ops): extract and invalid \
               archive error",
};

const PROGRESS: Meta = Meta {
    name: "archive_progress",
    risk: "a running compression shows no progress pill, or the pill stays after the archive \
           landed, or the archive is published before its archiver finished",
    doc: "docs/behavior/behavior-files.md#application-launching-and-menus",
    paths: &[
        "packages/file-manager/files/src/app",
        "packages/file-manager/files-ops/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey files_cases.py archives (case files-ops): the archive progress \
               pill held by a gated archiver",
};

fn bsdtar(args: &[&str], folder: &Path) {
    let status = Command::new("bsdtar")
        .args(args)
        .current_dir(folder)
        .status()
        .expect("start bsdtar");
    assert!(status.success(), "bsdtar {args:?}");
}

fn config(home: &Path, extra: &str) -> String {
    let path = home.join("files-journey.conf");
    let text = format!("files {{\n folders-first = yes\n{extra}}}\nanimations = off\n");
    std::fs::write(&path, text).expect("config");

    path.to_str().expect("utf-8").to_owned()
}

fn map_files(journey: &mut Journey, config: &str, dir: &Path, env: &[(&str, &str)]) -> usize {
    let dir = dir.to_str().expect("utf-8");
    let files = journey.launch_env(env!("CARGO_BIN_EXE_files"), &["--config", config, dir], env);
    journey.until("Files to map its window", |j| {
        j.windows()
            .iter()
            .any(|w| w.app_id.as_deref() == Some("files"))
    });
    settled(journey);

    files
}

#[test]
fn archive_extract() {
    stilra_journey::run(&EXTRACT, Options::default(), |journey: &mut Journey| {
        let home = journey.home();
        let source = home.join("source");
        let folder = home.join("Archives");
        std::fs::create_dir_all(&source).expect("source");
        std::fs::create_dir_all(&folder).expect("folder");
        std::fs::write(source.join("good.txt"), "good payload").expect("member");
        std::fs::write(source.join("bad.txt"), "archive payload").expect("member");
        let store = [
            "--format",
            "zip",
            "--options",
            "zip:compression=store",
            "-cf",
        ];
        let good = folder.join("good.zip");
        let bad = folder.join("bad.zip");

        for (zip, member) in [(&good, "good.txt"), (&bad, "bad.txt")] {
            let args = [&store[..], &[zip.to_str().expect("utf-8"), member]].concat();
            bsdtar(&args, &source);
        }

        // The stored payload is damaged in place: the archive's checksum no longer fits.
        let mut bytes = std::fs::read(&bad).expect("zip");
        let at = bytes
            .windows(15)
            .position(|window| window == b"archive payload")
            .expect("stored payload");
        bytes[at..at + 15].copy_from_slice(b"damaged payload");
        std::fs::write(&bad, bytes).expect("damaged zip");

        let config = config(&home, "");
        let files = map_files(journey, &config, &folder, &[("WM_FILES_TRACE", "1")]);

        // Rows: bad.zip, good.zip. The damaged archive fails: the error is raised and shown,
        // and nothing of it is left behind.
        let before = journey.frame();
        journey.key("Home");
        journey.key("Return");
        journey.until("the damaged archive to report an error", |j| {
            j.app(files).log().contains("files-op-error")
        });
        let log = journey.app(files).log();
        assert!(
            log.contains("bsdtar"),
            "the error names the archiver: {log}"
        );
        assert!(
            !log.contains("files-op-done"),
            "the damaged archive was reported done"
        );
        // The "File operation stopped" card, centred in the 1280x800 window.
        let card = [470, 330, 580, 200];
        journey.until_frame("the error dialog to open", |now| {
            frame::max_difference(&before, now, card) > 20
        });
        // The shared modal (432x190 at 544,332) leads with Cancel and ends with the primary
        // Retry; Cancel closes it and the queue goes on.
        let cancel = Input::PointerTo { x: 776.0, y: 482.0 };
        journey.input(cancel);

        for down in [true, false] {
            journey.input(Input::Button {
                code: BUTTON_LEFT,
                down,
            });
        }

        journey.until_frame("the error dialog to close", |now| {
            frame::max_difference(&before, now, card) <= 20
        });
        assert!(
            !folder.join("bad").exists(),
            "a damaged archive left its folder"
        );

        // The valid archive extracts next to itself.
        journey.key("Home");
        journey.key("Down");
        journey.key("Return");
        // The smart default puts a lone member in a folder named after the archive.
        let member = folder.join("good/good.txt");
        journey.until("the valid archive to extract", |_| member.exists());
        assert_eq!(
            std::fs::read_to_string(&member).expect("member"),
            "good payload",
            "extracted content"
        );
        journey.until("the extract to finish", |j| {
            j.app(files).log().contains("files-op-done kind=extract")
        });
        let original = std::fs::read(&good).expect("ordinary extraction keeps the archive");

        click_extract_and_trash(journey, files);
        let second = folder.join("good (2)/good.txt");
        journey.until("the archive to move to Trash after extraction", |_| {
            !good.exists() && second.exists()
        });
        assert_eq!(std::fs::read(&second).unwrap(), b"good payload");
        journey.key("Ctrl+z");
        journey.until(
            "Undo to restore the archive and remove only its new copy",
            |_| good.exists() && !second.exists(),
        );
        assert_eq!(std::fs::read(good).unwrap(), original);
        assert!(member.exists());
    });
}

fn click_extract_and_trash(journey: &mut Journey, files: usize) {
    // Rows: good/, bad.zip, good.zip. Choose Extract and Trash Archive.
    journey.until("Files to list the new folder", |j| {
        j.app(files).log().contains("files-frame n=3 ")
    });
    let before_menu = journey.frame();
    click(journey, ROW_Y[2], BUTTON_RIGHT);
    journey.until("the archive context menu", |j| {
        j.app(files).log().contains("files-menu-ready")
    });
    journey.until_frame("the menu to appear", |now| {
        frame::max_difference(&before_menu, now, [615, 240, 160, 160]) > 20
    });
    journey.shot("archive-menu");

    // Centre of the fourth row in the menu anchored at (600, 190).
    journey.input(Input::PointerTo { x: 700.0, y: 322.0 });
    for down in [true, false] {
        journey.input(Input::Button {
            code: BUTTON_LEFT,
            down,
        });
    }
}

/// Holds the archiver until the `gate` fifo is written, signalling `ready` first.
fn gated_archiver(home: &Path) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let script = home.join("archiver.sh");
    let gate = home.join("hold-archive");
    let ready = home.join("archiver-ready");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nif [ \"$1\" = -a ] && [ -p {gate} ]; then\n  : > {ready}\n  \
             read -r go < {gate}\nfi\nexec bsdtar \"$@\"\n",
            gate = gate.display(),
            ready = ready.display()
        ),
    )
    .expect("archiver");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("mode");
    let status = Command::new("mkfifo").arg(&gate).status().expect("mkfifo");
    assert!(status.success(), "mkfifo");

    (script, gate, ready)
}

#[test]
fn archive_progress() {
    stilra_journey::run(&PROGRESS, Options::default(), |journey: &mut Journey| {
        let home = journey.home();
        let folder = home.join("Compress");
        std::fs::create_dir_all(&folder).expect("folder");
        std::fs::write(folder.join("a.txt"), "a\n").expect("file");
        let (script, gate, ready) = gated_archiver(&home);
        let extra = format!(" archiver = {}\n", script.display());
        let config = config(&home, &extra);
        map_files(journey, &config, &folder, &[]);

        // Compress, accept: the archiver now waits on the gate.
        compress_dialog(journey, ROW_Y[0]);
        let dialog = journey.frame();
        journey.key("Return");
        journey.until("the archiver to start", |_| ready.exists());
        let [width, height] = [dialog.width as i32, dialog.height as i32];
        let pill = [width / 2 - 80, height - 60, 160, 60];
        let held = journey.until_frame("the progress pill to appear", |now| {
            frame::max_difference(&dialog, now, pill) > 20
        });
        let archive = folder.join("a.zip");
        assert!(
            !archive.exists(),
            "the archive appeared before its archiver finished"
        );
        assert!(held.mean(BODY).iter().all(|channel| *channel > 0.0));

        // Release the archiver: the archive lands and the pill goes away.
        std::fs::write(&gate, "go\n").expect("open the gate");
        journey.until("the archive to land", |_| archive.exists());
        journey.until_frame("the pill to disappear", |now| {
            frame::max_difference(&dialog, now, pill) <= 20
        });
    });
}

stilra_journey::catalog!(EXTRACT, PROGRESS);
