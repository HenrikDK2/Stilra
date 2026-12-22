//! A file operation that needs an answer shows its popup by itself, wherever the keyboard is:
//! the context menu holds it while the operation already fails, and another window can take it.

use std::os::unix::fs::PermissionsExt;

use stilra_journey::files_b::settled;
use stilra_journey::frame::{Pixels, rgb};
use stilra_journey::{BUTTON_RIGHT, Control, Frame, Journey, Meta, Options, Rect, files_a};

const PERMISSION: Meta = Meta {
    name: "permission_popup",
    risk: "a file that cannot be removed for lack of permission says so only in the footer, or \
           its popup disappears there when another window takes the keyboard",
    doc: "docs/usage/files.md#moving-and-deleting",
    paths: &["packages/stilra-files/main/src/app/ops_ui.rs"],
    replaces: "none (new journey)",
    ..Meta::DEFAULT
};

/// The label of "Delete with administrator rights", the popup's only red text.
const DESTRUCTIVE: u32 = 0xff8c90;

fn popup(frame: &Frame, [x, y, w, h]: Rect) -> bool {
    frame
        .pixels([x + w / 2 - 280, y + h / 2 - 160, 560, 320])
        .any(|(_, _, pixel)| pixel == rgb(DESTRUCTIVE))
}

#[test]
fn permission_popup() {
    stilra_journey::run(&PERMISSION, Options::default(), |journey: &mut Journey| {
        let folder = journey.home().join("Locked");
        std::fs::create_dir_all(&folder).expect("folder");
        let file = folder.join("kept.txt");
        std::fs::write(&file, "kept").expect("file");
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).expect("mode");
        let app = files_a::launch(journey, env!("CARGO_BIN_EXE_stilra-files"), &folder, "");
        files_a::until_logged(journey, app, "files-idle");
        let files = journey.focused();
        let window = journey.content("files");
        settled(journey);
        assert!(
            !popup(&journey.frame(), window),
            "no popup before the operation"
        );

        // "Move to Trash" is the last row of the context menu, which holds the keyboard.
        journey.pointer_to(f64::from(window[0] + 400), f64::from(window[1] + 106));
        journey.frames(1);
        for down in [true, false] {
            journey.button(BUTTON_RIGHT, down);
        }
        files_a::until_logged(journey, app, "files-menu-ready");
        settled(journey);
        journey.key("End");
        journey.key("Return");
        files_a::until_logged(journey, app, "files-op-error");
        settled(journey);
        assert!(
            popup(&journey.frame(), window),
            "the permission error waits in the footer instead of a popup"
        );

        // Another window takes the keyboard: the question stays in sight.
        let client = journey.add_client();
        journey.client(client).create_window("other", 0x20_30_40);
        journey.until_mapped("other");
        settled(journey);
        assert_ne!(
            journey.focused(),
            files,
            "the other window has the keyboard"
        );
        let window = journey.content("files");
        assert!(
            popup(&journey.frame(), window),
            "the popup went to the footer with the keyboard"
        );

        assert!(file.exists(), "nothing was removed");
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).expect("mode");
    });
}

stilra_journey::catalog!(PERMISSION);
