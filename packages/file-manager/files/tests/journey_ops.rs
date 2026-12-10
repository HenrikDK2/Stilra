//! Files operations through the keyboard: trash and undo, rename, copy and paste into a
//! folder, a name conflict that Skip must leave alone, and cut-and-paste as a move.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use stilra_journey::files_b::{settled, solid_png};
use stilra_journey::{Clock, Control, Frame, Journey, Meta, Options, frame};

const FILE_OPS: Meta = Meta {
    name: "file_ops",
    risk: "Delete or Undo loses the file or its permissions, rename or paste puts the file under \
           the wrong name or place, a paste over a taken name replaces it without asking or \
           Skip still overwrites, or a cut-and-paste leaves the source behind",
    doc: "docs/behavior/behavior-files.md#trash-and-drag-operations",
    paths: &[
        "packages/file-manager/files/src/app",
        "packages/file-manager/files-ops/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/files_cases.py operate (case files-ops): trash, undo, rename, \
               copy, conflict, move; the archive, removable-drive and menu-geometry parts are \
               not ported, see the commit body",
};

/// A window body right of the sidebar, below the header, in a 1280x800 output.
const BODY: [i32; 4] = [242, 54, 1038, 714];

fn keys(journey: &mut Journey, names: &[&str]) {
    for name in names {
        journey.key(name);
    }
}

/// Selects the row `index` of the listing (Home, then Down).
fn select(journey: &mut Journey, index: usize) {
    journey.key("Home");

    for _ in 0..index {
        journey.key("Down");
    }
}

fn wait_for(journey: &mut Journey, what: &str, ready: impl Fn() -> bool) {
    journey.until(what, |_| ready());
}

fn redraw(journey: &mut Journey, what: &str, before: &Frame) {
    journey.until_frame(what, |now| frame::max_difference(before, now, BODY) > 20);
}

fn text(path: &Path) -> String {
    std::fs::read_to_string(path).expect("readable file")
}

#[test]
fn file_ops() {
    stilra_journey::run(&FILE_OPS, Options::default(), |journey: &mut Journey| {
        let home = journey.home();
        let folder = home.join("Shots");
        let dest = folder.join("dest");
        std::fs::create_dir_all(&dest).expect("folders");
        let image = folder.join("shot.png");
        let png = solid_png(0xeb15a1);
        std::fs::write(&image, &png).expect("image");
        std::fs::set_permissions(&image, std::fs::Permissions::from_mode(0o600)).expect("mode");
        std::fs::write(folder.join("second.png"), "Incoming").expect("file");
        std::fs::write(dest.join("second.png"), "Existing").expect("file");
        let config = home.join("files-journey.conf");
        std::fs::write(
            &config,
            "files {\n folders-first = yes\n}\nanimations = off\n",
        )
        .expect("config");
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

        // Rows: dest, second.png, shot.png.
        select(journey, 2);
        journey.key("Delete");
        wait_for(journey, "Delete to trash the image", || !image.exists());
        journey.key("Ctrl+z");
        wait_for(journey, "Undo to restore the image", || image.exists());
        assert_eq!(
            std::fs::read(&image).expect("image"),
            png,
            "undo restores the content"
        );
        let mode = std::fs::metadata(&image)
            .expect("image")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "undo restores the permissions");
        settled(journey);

        // Rename: F2 edits the stem, the extension stays.
        let renamed = folder.join("renamed.png");
        select(journey, 2);
        journey.key("F2");
        journey.text("renamed");
        journey.key("Return");
        wait_for(journey, "the rename to land", || renamed.exists());
        assert!(!image.exists(), "rename left the old name behind");
        assert_eq!(std::fs::read(&renamed).expect("renamed"), png);
        settled(journey);

        // Copy into dest: rows dest, renamed.png, second.png.
        select(journey, 1);
        keys(journey, &["Ctrl+c", "Home", "Return"]);
        settled(journey);
        journey.key("Ctrl+v");
        let copied = dest.join("renamed.png");
        wait_for(journey, "the copy to land", || copied.exists());
        assert_eq!(std::fs::read(&copied).expect("copy"), png, "copy content");
        assert!(renamed.exists(), "copy removed the source");

        // A taken name asks, and Skip keeps what is there. Back in Shots, copy second.png
        // (Incoming) into dest, which holds second.png (Existing).
        settled(journey);
        journey.key("BackSpace");
        settled(journey);
        select(journey, 2);
        keys(journey, &["Ctrl+c", "Home", "Return"]);
        settled(journey);
        let before = journey.frame();
        journey.key("Ctrl+v");
        redraw(journey, "the name conflict dialog to open", &before);
        journey.key("s");

        // Move: cut dest/renamed.png, free the name above, paste there.
        select(journey, 0);
        journey.key("Ctrl+x");
        journey.key("BackSpace");
        settled(journey);
        std::fs::remove_file(&renamed).expect("free the name");
        journey.key("Ctrl+v");
        wait_for(journey, "the move to land", || {
            renamed.exists() && !copied.exists()
        });
        assert_eq!(
            std::fs::read(&renamed).expect("moved"),
            png,
            "moved content"
        );

        // Everything queued has run: Skip left the existing file and made no second one.
        assert_eq!(
            text(&dest.join("second.png")),
            "Existing",
            "Skip replaced the file"
        );
        assert!(!dest.join("second (2).png").exists(), "Skip kept both");
    });
}

stilra_journey::catalog!(FILE_OPS);
