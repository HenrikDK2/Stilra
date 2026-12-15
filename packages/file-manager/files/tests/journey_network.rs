//! Native Network location, error and cancellation rendering in the isolated no-bus session.
//! This checks the UI without contacting an SMB server.

use stilra_journey::{
    Clock, Control, Frame, Input, Journey, Meta, Options, Pixels, Rect, files_a, frame,
};

const NETWORK_DIALOG: Meta = Meta {
    name: "network_dialog",
    risk: "An SMB address opens as a local path, destination breadcrumbs cannot be activated, \
           errors are invisible, or dismissing the modal loses the local folder",
    doc: "docs/usage/files.md#network-shares",
    paths: &[
        "packages/file-manager/files/src/app/network.rs",
        "packages/file-manager/files/src/app/network",
        "packages/file-manager/files/src/app/pathbar.rs",
        "packages/file-manager/files/src/app/pathbar",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

/// Park over empty footer space before each comparison, so hover cannot change it.
fn park(journey: &mut Journey, [x, y, width, height]: Rect) {
    journey.input(Input::PointerTo {
        x: f64::from(x + width - 8),
        y: f64::from(y + height - 8),
    });
    files_a::settle(journey);
}

fn visible(frame: &Frame, [x, y, width, height]: Rect) -> bool {
    let title = [x + 24, y + 24, width - 48, 24];
    let address = [x + 28, y + 76, width - 56, 28];
    let notice = [x + 24, y + 156, width - 48, 40];
    let open = [x + width - 144, y + height - 52, 116, 24];

    frame.count([x, y, width, height], frame::rgb(0x493366), 0) > 20_000
        && frame.count(title, frame::rgb(0xeceef2), 24) > 80
        && frame.count(address, frame::rgb(0xeceef2), 24) > 80
        && frame.count(notice, frame::rgb(0xb6bcc8), 24) > 100
        // Retry is enabled after the unavailable-service error.
        // During the initial connection the unchanged destination disables it.
        && frame.count(open, frame::rgb(0x1266aa), 0) > 1_500
}

fn open(journey: &mut Journey, card: Rect) {
    journey.key("Ctrl+l");
    journey.key("Ctrl+a");
    journey.text("smb");
    // US-layout Shift+semicolon types the colon missing from Journey::text's map.
    journey.chord(&[42], 39);
    journey.advance(std::time::Duration::ZERO);
    journey.text("//192.0.2.1/share");
    journey.key("Return");
    journey.until_frame("Network to show its address and service error", |shown| {
        visible(shown, card)
    });
}

fn restored(journey: &mut Journey, before: &Frame, content: Rect, areas: [Rect; 2]) {
    park(journey, content);
    journey.until_frame("the original path and local file to return", |shown| {
        areas
            .into_iter()
            .all(|area| files_a::same(before, area, shown, area))
    });
}

fn ancestors(journey: &mut Journey, [x, y, width, _]: Rect) {
    let address = [x + 28, y + 76, width - 56, 28];
    let location = [x + 24, y + 116, width - 144, 32];
    journey.key("Tab");
    files_a::settle(journey);
    let share = journey.frame();
    journey.key("Return");
    journey.until_frame(
        "the focused server breadcrumb to replace the share address",
        |shown| {
            !files_a::same(&share, address, shown, address)
                && !files_a::same(&share, location, shown, location)
        },
    );
    journey.shot("network-server-location");

    let server = journey.frame();
    files_a::click(journey, x + 48, y + 132);
    journey.until_frame(
        "the Network breadcrumb to return to server discovery",
        |shown| {
            !files_a::same(&server, address, shown, address)
                && !files_a::same(&server, location, shown, location)
        },
    );
    journey.shot("network-discovery-location");
}

#[test]
fn network_dialog() {
    stilra_journey::run(
        &NETWORK_DIALOG,
        Options::default(),
        |journey: &mut Journey| {
            let folder = files_a::folder(journey, "NetworkFixture", &["kept-local.txt".into()]);
            let app = files_a::launch(journey, env!("CARGO_BIN_EXE_files"), &folder, "");
            files_a::listed(journey, app, &folder, 1);
            let content = journey.window("files").content.expect("laid out");
            let [x, y, width, height] = content;
            let modal_height = (height - 32).clamp(1, 520);
            let card = [
                x + (width - 480) / 2,
                y + (height - modal_height) / 2,
                480,
                modal_height,
            ];
            let areas = [
                [x + 130, y + 10, width - 354, 32],
                [x + 240, y + 80, width - 256, height - 112],
            ];
            park(journey, content);
            // The first presented frame can still lack the asynchronous size and date.
            let before = journey.until_frame("file metadata painted before comparison", |f| {
                f.count([x + 640, y + 90, 200, 30], frame::rgb(0xb6bcc8), 32) > 24
            });
            journey.shot("local-folder");

            // The harness points D-Bus at a private nonexistent socket. This address
            // therefore produces a local service error, with no external network use.
            open(journey, card);
            journey.shot("network-service-error");
            ancestors(journey, card);
            journey.key("Escape");
            restored(journey, &before, content, areas);
            journey.shot("network-escape-cancelled");

            open(journey, card);
            let [left, top, _, height] = card;
            files_a::click(journey, left + 280, top + height - 40);
            restored(journey, &before, content, areas);
            journey.shot("network-pointer-cancelled");
            assert_eq!(
                std::fs::read_to_string(folder.join("kept-local.txt")).expect("local file"),
                "x",
                "the original file is untouched"
            );
        },
    );
}

const SIDEBAR_NETWORK: Meta = Meta {
    name: "sidebar_network",
    risk: "Folding Network hides unrelated bookmarks, Browse is unreachable at minimum sidebar \
           width, or its indented hit area opens a folder instead of network discovery",
    paths: &[
        "packages/file-manager/files/src/app/sidebar",
        "libs/toolkit/ui/src/widgets/section_list.rs",
    ],
    ..NETWORK_DIALOG
};

#[test]
fn sidebar_network() {
    let options = Options {
        size: (720, 420),
        ..Options::default()
    };
    stilra_journey::run(&SIDEBAR_NETWORK, options, |journey| {
        let folder = files_a::folder(journey, "Local", &["stay.txt".into()]);
        let pinned = files_a::folder(journey, "Receipts", &[]);
        let gtk = stilra_journey::panel::xdg("XDG_CONFIG_HOME").join("gtk-3.0");
        std::fs::create_dir_all(&gtk).expect("bookmark directory");
        std::fs::write(gtk.join("bookmarks"), stilra_os::file_uri::encode(&pinned))
            .expect("bookmark");
        let app = files_a::launch(
            journey,
            env!("CARGO_BIN_EXE_files"),
            &folder,
            "files {\n sidebar-width = 160\n}\n",
        );
        files_a::listed(journey, app, &folder, 1);
        let content = journey.window("files").content.expect("laid out");
        let [x, y, width, height] = content;
        park(journey, content);

        // Only Home and Trash precede Network. The bookmark moves up exactly
        // one row when Browse disappears, keeping its painted label intact.
        let label = [x + 56, y + 256, 84, 24];
        let shifted = [label[0], label[1] - 32, label[2], label[3]];
        let expanded = journey.until_frame("minimum width and visible bookmark", |f| {
            f.count([x + 159, y + 100, 1, 200], frame::rgb(0x715a8b), 0) > 160
                && f.count(label, frame::rgb(0xeceef2), 32) > 20
                && f.count([x + 56, y + 322, 84, 24], frame::rgb(0xeceef2), 32) > 20
        });
        assert!(!files_a::same(&expanded, label, &expanded, shifted));
        // The narrow label fits before the right margin with no trailing word.
        let ink = frame::rgb(0xeceef2);
        assert!(expanded.count([x + 56, y + 188, 54, 24], ink, 32) > 20);
        assert_eq!(expanded.count([x + 111, y + 188, 30, 24], ink, 32), 0);
        journey.shot("narrow-sidebar");
        files_a::click(journey, x + 70, y + 172);
        journey.until_frame("Network folds independently of Bookmarks", |f| {
            files_a::same(&expanded, label, f, shifted)
        });
        journey.shot("network-folded");

        journey.key("Return");
        journey.until_frame("keyboard reopens Network", |f| {
            files_a::same(&expanded, label, f, label)
        });
        journey.key("Down");
        journey.until_frame("keyboard focus moves to Browse", |f| {
            f.count([x + 12, y + 184, 136, 32], frame::rgb(0x19e7f2), 0) > 12
        });

        // The last device does not fit until the sidebar scrolls.
        journey.key("End");
        journey.until_frame("the last drive scrolls fully into view", |f| {
            f.count([x + 24, y + height - 94, 2, 60], frame::rgb(0x19e7f2), 0) > 40
        });
        journey.shot("sidebar-end");
        journey.key("Home");
        journey.until_frame("Home scrolls back to Places", |f| {
            f.count([x + 12, y + 52, 2, 32], frame::rgb(0x19e7f2), 0) > 10
        });

        // Press inside the child indent, left of the icon. The whole row is active.
        files_a::click(journey, x + 16, y + 200);
        let left = x + (width - 480) / 2;
        let modal = [left, y + 16, 480, height - 32];
        journey.until_frame("Browse opens Network", |f| {
            f.count(modal, frame::rgb(0x493366), 0) > 20_000
                && f.count([left + 24, y + 40, 100, 24], ink, 24) > 80
                && f.count([left + 24, y + 88, 432, 36], frame::rgb(0x19e7f2), 0) > 400
        });
        journey.shot("narrow-network");
        journey.key("Escape");
        restored(
            journey,
            &expanded,
            content,
            [
                [x + 130, y + 10, width - 354, 32],
                [x + 164, y + 84, 180, 42],
            ],
        );
        files_a::click(journey, x + 76, y + 268);
        files_a::listed(journey, app, &pinned, 0);
    });
}

stilra_journey::catalog!(NETWORK_DIALOG, SIDEBAR_NETWORK);
