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

fn centered([x, y, width, height]: Rect, h: i32) -> Rect {
    [x + (width - 480) / 2, y + (height - h) / 2, 480, h]
}

fn service_error(frame: &Frame, [x, y, width, height]: Rect) -> bool {
    let title = [x + 72, y + 24, width - 196, 36];
    let notice = [x + 24, y + height - 116, width - 48, 40];
    let open = [x + width - 144, y + height - 52, 116, 24];

    frame.count([x, y, width, height], frame::rgb(0x493366), 0) > 20_000
        && frame.count(title, frame::rgb(0xeceef2), 24) > 80
        && frame.count(notice, frame::rgb(0xff6b5e), 32) > 100
        && frame.count(open, frame::rgb(0x1266aa), 0) > 1_500
}

fn address(journey: &mut Journey, path: &str) {
    journey.key("Ctrl+a");
    journey.text("smb");
    // US-layout Shift+semicolon types the colon missing from Journey::text's map.
    journey.chord(&[42], 39);
    journey.advance(std::time::Duration::ZERO);
    journey.text(path);
}

fn open(journey: &mut Journey, card: Rect) -> Frame {
    journey.key("Ctrl+l");
    address(journey, "//192.0.2.1/share");
    journey.key("Return");
    journey.until_frame("Network to show its address and service error", |shown| {
        service_error(shown, card)
            && shown.count(
                [card[0] + 24, card[1] + 60, 432, 32],
                frame::rgb(0xeceef2),
                32,
            ) > 40
    })
}

fn restored(journey: &mut Journey, before: &Frame, content: Rect, areas: [Rect; 2]) -> Frame {
    park(journey, content);
    journey.until_frame("the original path and local file to return", |shown| {
        areas
            .into_iter()
            .all(|area| files_a::same(before, area, shown, area))
    })
}

fn ancestors(journey: &mut Journey, card: Rect) {
    let [x, y, _, _] = card;
    let location = [x + 24, y + 60, 336, 32];
    let title = [x + 72, y + 24, 284, 32];
    journey.key("Tab");
    let share = journey.until_frame("keyboard focus on the server breadcrumb", |f| {
        f.count(location, frame::rgb(0x19e7f2), 0) > 20
    });
    journey.key("Return");
    let server = journey.until_frame(
        "the focused server breadcrumb to replace the share",
        |shown| {
            service_error(shown, card)
                && !files_a::same(&share, location, shown, location)
                && !files_a::same(&share, title, shown, title)
        },
    );
    journey.shot_frame("network-server-location", &server);

    files_a::click(journey, x + 48, y + 76);
    let discovery = centered(card, 196);
    let shown = journey.until_frame(
        "the Network breadcrumb to return to server discovery",
        |shown| {
            service_error(shown, discovery)
                && !files_a::same(&server, title, shown, title)
                && !files_a::same(&server, location, shown, location)
        },
    );
    journey.shot_frame("network-discovery-location", &shown);
}

fn enter_address(journey: &mut Journey, content: Rect) {
    let discovery = centered(content, 196);
    journey.until_frame("Browse opens Network", |f| service_error(f, discovery));
    journey.shot("narrow-network");
    let [x, y, _, h] = discovery;
    files_a::click(journey, x + 86, y + h - 40);
    let [left, top, ..] = centered(content, 232);
    let input = [left + 24, top + 92, 432, 36];
    let open = [left + 332, top + 176, 124, 32];
    journey.until_frame("Enter address focuses an empty field", |f| {
        f.count(input, frame::rgb(0x19e7f2), 0) > 400 && f.count(open, frame::rgb(0x1266aa), 0) == 0
    });
    address(journey, "///share");
    let feedback = [left + 24, top + 136, 432, 20];
    journey.until_frame("invalid address explains the missing server", |f| {
        f.count(feedback, frame::rgb(0xff6b5e), 32) > 50
            && f.count(open, frame::rgb(0x1266aa), 0) == 0
    });
    journey.shot("invalid-address");
    address(journey, "//192.0.2.1/share");
    journey.until_frame("a valid share restores Connect and clears the error", |f| {
        f.count(feedback, frame::rgb(0xff6b5e), 32) == 0
            && f.count(open, frame::rgb(0x1266aa), 0) > 1500
    });
    files_a::click(journey, left + 32, top + 40);
    journey.until_frame("Back restores discovery and its error", |f| {
        service_error(f, discovery)
    });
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
            let card = centered(content, 212);
            let areas = [
                [x + 130, y + 10, width - 354, 32],
                [x + 240, y + 80, width - 256, height - 112],
            ];
            park(journey, content);
            // The first presented frame can still lack the asynchronous size and date.
            let before = journey.until_frame("file metadata painted before comparison", |f| {
                f.count([x + 640, y + 90, 200, 30], frame::rgb(0xb6bcc8), 32) > 24
            });
            journey.shot_frame("local-folder", &before);

            // The harness points D-Bus at a private nonexistent socket. This address
            // therefore produces a local service error, with no external network use.
            {
                let matched = open(journey, card);
                journey.shot_frame("network-service-error", &matched);
            }
            ancestors(journey, card);
            journey.key("Escape");
            {
                let matched = restored(journey, &before, content, areas);
                journey.shot_frame("network-escape-cancelled", &matched);
            }

            open(journey, card);
            let [left, top, _, height] = card;
            files_a::click(journey, left + 280, top + height - 40);
            {
                let matched = restored(journey, &before, content, areas);
                journey.shot_frame("network-pointer-cancelled", &matched);
            }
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
        size: (720, 452),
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
        // two rows when Browse and Connect disappear, keeping its painted label intact.
        let label = [x + 56, y + 288, 84, 24];
        let shifted = [label[0], label[1] - 64, label[2], label[3]];
        let expanded = journey.until_frame("minimum width and visible bookmark", |f| {
            f.count([x + 159, y + 100, 1, 200], frame::rgb(0x715a8b), 0) > 160
                && f.count(label, frame::rgb(0xeceef2), 32) > 20
                && f.count([x + 56, y + 354, 84, 24], frame::rgb(0xeceef2), 40) > 30
        });
        assert!(!files_a::same(&expanded, label, &expanded, shifted));
        // The narrow label fits before the right margin with no trailing word.
        let ink = frame::rgb(0xeceef2);
        assert!(expanded.count([x + 56, y + 188, 54, 24], ink, 40) > 30);
        assert_eq!(expanded.count([x + 111, y + 188, 30, 24], ink, 40), 0);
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

        journey.key("Down");
        journey.key("Return");
        let [left, top, ..] = centered(content, 232);
        let input = [left + 24, top + 92, 432, 36];
        let open = [left + 332, top + 176, 124, 32];
        journey.until_frame("Connect opens directly with a focused address", |f| {
            f.count(input, frame::rgb(0x19e7f2), 0) > 400
                && f.count(open, frame::rgb(0x1266aa), 0) == 0
        });
        journey.text("studio/share");
        journey.until_frame("A share path enables Connect", |f| {
            f.count(open, frame::rgb(0x1266aa), 0) > 1500
        });
        journey.shot("direct-smb");
        journey.key("Escape");
        journey.until_frame("Cancelling returns to the bookmark list", |f| {
            files_a::same(&expanded, label, f, label)
        });

        // The last device does not fit until the sidebar scrolls.
        journey.key("End");
        journey.until_frame("the last drive scrolls fully into view", |f| {
            f.count([x + 24, y + height - 94, 2, 60], frame::rgb(0x19e7f2), 0) > 40
        });
        journey.shot("sidebar-end");
        journey.key("Home");
        journey.until_frame("Home scrolls back to Places", |f| {
            f.count([x + 4, y + 52, 2, 32], frame::rgb(0x19e7f2), 0) > 10
        });

        // Press inside the child indent, left of the icon. The whole row is active.
        files_a::click(journey, x + 16, y + 200);
        enter_address(journey, content);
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
        files_a::click(journey, x + 76, y + 300);
        files_a::listed(journey, app, &pinned, 0);
    });
}

stilra_journey::catalog!(NETWORK_DIALOG, SIDEBAR_NETWORK);
