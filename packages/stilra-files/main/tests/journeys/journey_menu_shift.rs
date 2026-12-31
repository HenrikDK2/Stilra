//! Files context menu Shift alternates: Shift held while the menu is open turns "Move to
//! Trash" into the confirmed "Delete permanently" at once, and releasing it turns it back.

use stilra_journey::files_a;
use stilra_journey::files_b::settled;
use stilra_journey::{BUTTON_RIGHT, Journey, Meta, Options};

const MENU_SHIFT: Meta = Meta {
    name: "menu_shift",
    risk: "The open context menu ignores Shift pressed after it opened, so its removal row \
           keeps trashing instead of asking to delete permanently, or stays on delete after \
           Shift is released",
    doc: "docs/usage/files.md#moving-and-deleting",
    paths: &[
        "packages/stilra-files/menu/src",
        "packages/stilra-files/app-ops/src/menu",
        "packages/stilra-files/app-state/src/menu",
        "packages/stilra-files/main/src/app/window.rs",
    ],
    replaces: "none (new journey)",
    ..Meta::DEFAULT
};

const SHIFT: u32 = 42;

fn open_menu(journey: &mut Journey, app: usize, opened: usize) {
    journey.pointer_to(600.0, 106.0);
    journey.frames(1);

    for down in [true, false] {
        journey.button(BUTTON_RIGHT, down);
    }

    journey.until("the context menu", |j| {
        log(j, app).matches("files-menu-ready").count() >= opened
    });
    settled(journey);
}

fn log(journey: &mut Journey, app: usize) -> String {
    String::from_utf8_lossy(&journey.app(app).log_bytes()).into_owned()
}

#[test]
fn menu_shift() {
    stilra_journey::run(&MENU_SHIFT, Options::default(), |journey: &mut Journey| {
        let folder = journey.home().join("Shift");
        std::fs::create_dir_all(&folder).expect("folder");
        let (kept, trashed) = (folder.join("a.txt"), folder.join("b.txt"));
        std::fs::write(&kept, "a").expect("file");
        std::fs::write(&trashed, "b").expect("file");
        let app = files_a::launch(journey, env!("CARGO_BIN_EXE_stilra-files"), &folder, "");
        files_a::until_logged(journey, app, "files-idle");

        // Shift pressed after the menu opened: the last row is the confirmed delete, so
        // activating it keeps the file until the owner confirms.
        open_menu(journey, app, 1);
        journey.send_key(SHIFT, true);
        settled(journey);
        journey.key("End");
        journey.key("Return");
        settled(journey);
        journey.send_key(SHIFT, false);
        assert!(
            kept.exists() && trashed.exists(),
            "delete waits for confirmation"
        );
        assert!(
            !log(journey, app).contains("files-op-done kind=trash"),
            "Shift turned Move to Trash into Delete permanently"
        );
        journey.key("Escape");
        settled(journey);

        // Shift pressed and released again: the row is back to Move to Trash.
        open_menu(journey, app, 2);
        journey.send_key(SHIFT, true);
        settled(journey);
        journey.send_key(SHIFT, false);
        settled(journey);
        journey.key("End");
        journey.key("Return");
        files_a::until_logged(journey, app, "files-op-done kind=trash");
    });
}

stilra_journey::catalog!(MENU_SHIFT);
