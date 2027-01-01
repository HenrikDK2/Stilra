//! Files share popover over a stand-in helper (`WM_FILES_TEST_SHARING`): the folder
//! menu opens it beside the folder with sharing off, the switch shares, Add person
//! issues a password, the shared folder carries a grid emblem, turning the switch
//! off asks first with Cancel focused, and an unsafe folder only explains why. No Samba, polkit or network is contacted.

use stilra_journey::appsmisc::rows::{BUTTON_RIGHT, ROW_Y, click};
use stilra_journey::files_a::until_logged;
use stilra_journey::files_b::settled;
use stilra_journey::{BUTTON_LEFT, Journey, Meta, Options};

const SHARING: Meta = Meta {
    name: "sharing_popover",
    risk: "Share on network opens nothing or shares without the switch, a person is added \
           without a password, stopping skips its confirmation, or an unsafe folder can be \
           shared",
    doc: "docs/usage/samba.md",
    paths: &[
        "packages/stilra-files/app-input/src/network/sharing.rs",
        "packages/stilra-files/sharing-ui/src",
        "packages/stilra-files/devices/src/local/sharing",
        "packages/stilra-files/devices/src/local/sharing.rs",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

const SHARED_FOLDER_GOES: Meta = Meta {
    name: "shared_folder_goes",
    risk: "Trashing a shared folder or deleting a parent of one leaves it shared, so a new \
           folder of that name is open to the same people, or nothing says that sharing ended",
    doc: "docs/usage/samba.md",
    paths: &[
        "packages/stilra-files/fileops/src/sharing.rs",
        "packages/stilra-files/devices/src/local/sharing/folders.rs",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

/// Right-clicks the row and chooses Share on network (above Properties and Trash).
fn share_menu(journey: &mut Journey, row: usize) {
    click(journey, ROW_Y[row], BUTTON_RIGHT);
    settled(journey);
    journey.key("End");
    journey.key("Up");
    journey.key("Up");
    journey.key("Return");
}

fn count(journey: &mut Journey, app: usize, line: &str) -> usize {
    String::from_utf8_lossy(&journey.app(app).log_bytes())
        .matches(line)
        .count()
}

fn until_count(journey: &mut Journey, app: usize, line: &str, at_least: usize) {
    journey.until(&format!("{at_least}× {line:?}"), |j| {
        count(j, app, line) >= at_least
    });
    settled(journey);
}

/// Shared, the folder carries an emblem in the grid and the sidebar lists it
/// under Network as This computer.
fn shared_grid(journey: &mut Journey, app: usize) {
    journey.key("Escape");
    until_logged(journey, app, "files-local-shares n=1");
    journey.key("Ctrl+2");
    settled(journey);
    journey.shot("shared-grid");
    journey.key("Ctrl+1");
    settled(journey);
}

#[test]
fn sharing_popover() {
    stilra_journey::run(&SHARING, Options::default(), |journey: &mut Journey| {
        let home = journey.home();
        let folder = home.join("Pictures");
        std::fs::create_dir_all(folder.join("Dotfiles/.ssh")).expect("folder");
        std::fs::create_dir_all(folder.join("Photos")).expect("folder");
        let config = home.join("files-journey.conf");
        std::fs::write(
            &config,
            "animations = off\nfiles {\n folders-first = yes\n}\n",
        )
        .expect("config");
        let args = [
            config.to_str().expect("utf-8"),
            folder.to_str().expect("utf-8"),
        ];
        let env = [
            ("WM_FILES_TRACE", "1"),
            ("WM_TEST_ANIMATIONS", "off"),
            ("WM_FILES_TEST_SHARING", home.to_str().expect("utf-8")),
        ];
        let app = journey.launch_env(
            env!("CARGO_BIN_EXE_stilra-files"),
            &["--config", args[0], args[1]],
            &env,
        );
        journey.until_mapped("files");
        settled(journey);

        // An unsafe folder opens the popover with one reason and nothing to switch.
        share_menu(journey, 0);
        until_logged(
            journey,
            app,
            "files-sharing shared=false people=0 refused=true",
        );
        settled(journey);
        journey.shot("unsafe-folder");
        journey.key("space");
        settled(journey);
        assert_eq!(
            count(journey, app, "files-sharing shared=true"),
            0,
            "unsafe folder shared"
        );
        journey.key("Escape");
        settled(journey);

        // Sharing starts off; focus is on the switch, so Space shares.
        share_menu(journey, 1);
        until_count(
            journey,
            app,
            "files-sharing shared=false people=0 refused=false",
            1,
        );
        journey.key("space");
        until_logged(journey, app, "files-sharing shared=true people=0");
        settled(journey);
        journey.shot("shared");

        // Add person: a name and Enter add them with a one-time password.
        for _ in 0..2 {
            journey.key("Tab");
        }
        journey.key("Return");
        journey.text("Anna");
        journey.key("Return");
        until_logged(journey, app, "files-sharing shared=true people=1");
        settled(journey);
        journey.shot("person-added");

        shared_grid(journey, app);

        // Reopened, focus lands on the address. The switch asks first with Cancel
        // focused, so Return keeps sharing; Stop sharing ends it.
        share_menu(journey, 1);
        until_count(journey, app, "files-sharing shared=true people=1", 2);
        settled(journey);
        journey.shot("final-files-popover");
        journey.key("Shift+Tab");
        journey.key("Return");
        settled(journey);
        settled(journey);
        journey.shot("stop-sharing-confirm");
        journey.key("Return");
        settled(journey);
        journey.key("Shift+Tab");
        journey.key("Return");
        settled(journey);
        journey.key("Right");
        journey.key("Return");
        until_count(
            journey,
            app,
            "files-sharing shared=false people=0 refused=false",
            2,
        );
        assert_eq!(
            count(journey, app, "files-sharing shared=true people=1"),
            2,
            "Cancel stopped sharing"
        );
        journey.key("Escape");
        settled(journey);
    });
}

/// Shares the folder in `row` from its popover and closes it.
fn share(journey: &mut Journey, app: usize, row: usize, opened: usize) {
    share_menu(journey, row);
    let closed = "files-sharing shared=false people=0 refused=false";
    until_count(journey, app, closed, opened);
    journey.key("space");
    until_count(journey, app, "files-sharing shared=true people=0", opened);
    journey.key("Escape");
    until_count(journey, app, "files-local-shares n=1", opened);
}

#[test]
fn shared_folder_goes() {
    stilra_journey::run(&SHARED_FOLDER_GOES, Options::default(), |journey| {
        let home = journey.home();
        let trips = home.join("Pictures/Trips");
        for name in ["Album", "Beach"] {
            std::fs::create_dir_all(trips.join(name)).expect("folder");
        }
        let app = journey.launch_env(
            env!("CARGO_BIN_EXE_stilra-files"),
            &[trips.to_str().expect("utf-8")],
            &[
                ("WM_FILES_TRACE", "1"),
                ("WM_TEST_ANIMATIONS", "off"),
                ("WM_FILES_TEST_SHARING", home.to_str().expect("utf-8")),
            ],
        );
        journey.until_mapped("files");
        settled(journey);

        share(journey, app, 0, 1);
        click(journey, ROW_Y[0], BUTTON_LEFT);
        journey.key("Delete");
        until_logged(journey, app, "files-op-done kind=trash status=ok");
        until_logged(journey, app, "Sharing of “Album” ended.");
        until_count(journey, app, "files-local-shares n=0", 1);
        assert!(!trips.join("Album").exists(), "not trashed");
        journey.shot("trashed-shared-folder");

        share(journey, app, 0, 2);
        journey.key("Alt+Up");
        settled(journey);
        click(journey, ROW_Y[0], BUTTON_LEFT);
        journey.key("Shift+Delete");
        settled(journey);
        journey.key("Right");
        journey.key("Return");
        until_logged(journey, app, "files-op-done kind=delete status=ok");
        until_logged(journey, app, "Sharing of “Beach” ended.");
        until_count(journey, app, "files-local-shares n=0", 2);
        assert!(!trips.exists(), "not deleted");

        // The folder can't leave its parent, but its sharing ended: the popup says so.
        let locked = home.join("Pictures/Locked");
        let mode = |bits| {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(bits)).expect("mode")
        };
        std::fs::create_dir_all(locked.join("Kept")).expect("folder");
        until_logged(journey, app, "files-listed n=1");
        settled(journey);
        click(journey, ROW_Y[0], BUTTON_LEFT);
        journey.key("Return");
        settled(journey);
        share(journey, app, 0, 3);
        mode(0o555);
        click(journey, ROW_Y[0], BUTTON_LEFT);
        journey.key("Delete");
        until_logged(
            journey,
            app,
            "files-op-unshared “Kept” is no longer shared.",
        );
        settled(journey);
        journey.shot("kept-but-unshared");
        mode(0o755);
        assert!(locked.join("Kept").exists(), "it was removed after all");
    });
}
