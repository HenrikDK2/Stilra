//! Native Network location, error and cancellation rendering in the isolated no-bus session.
//! This checks the UI without contacting an SMB server.

use stilra_journey::{Control, Frame, Journey, Meta, Options, Pixels, Rect, files_a, frame};

const NETWORK_DIALOG: Meta = Meta {
    name: "network_dialog",
    risk: "An SMB address opens as a local path, the address cannot be edited, \
           errors are invisible, or dismissing the modal loses the local folder",
    doc: "docs/usage/files.md#network-shares",
    paths: &[
        "packages/stilra-files/app-input/src/network.rs",
        "packages/stilra-files/app-state/src/network.rs",
        "packages/stilra-files/app-input/src/network",
        "packages/stilra-files/network-ui/src",
        "packages/stilra-files/app-nav/src/pathbar.rs",
        "packages/stilra-files/app-state/src/pathbar.rs",
        "packages/stilra-files/app-nav/src/pathbar",
        "packages/stilra-files/app-state/src/pathbar",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

/// Park over empty space before each comparison, so hover cannot change it.
fn park(journey: &mut Journey, [x, y, width, height]: Rect) {
    journey.pointer_to(x + width - 8, y + height - 8);
    files_a::settle(journey);
}

fn centered([x, y, width, height]: Rect, h: i32) -> Rect {
    [x + (width - 480) / 2, y + (height - h) / 2, 480, h]
}

fn service_error(frame: &Frame, [x, y, width, height]: Rect) -> bool {
    let title = [x + 72, y + 24, width - 196, 36];
    let notice = [x + 24, y + 50, width - 96, 22];
    let open = [x + width - 120, y + 84, 96, 36];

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
                [card[0] + 24, card[1] + 84, 328, 36],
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

fn retry(journey: &mut Journey, card: Rect, share: &Frame) {
    let [x, y, ..] = card;
    let location = [x + 24, y + 84, 328, 36];
    let button = [x + 360, y + 84, 96, 36];
    journey.key("Ctrl+l");
    address(journey, "//192.0.2.1");
    journey.key("Return");
    let server = journey.until_frame("a server retry shows Open and the edited address", |f| {
        service_error(f, card)
            && !files_a::same(share, location, f, location)
            && !files_a::same(share, button, f, button)
    });
    journey.shot_frame("network-server-location", &server);
}

fn enter_address(journey: &mut Journey, content: Rect) {
    let [left, top, ..] = centered(content, 268);
    let input = [left + 24, top + 84, 328, 36];
    let open = [left + 360, top + 84, 96, 36];
    journey.until_frame("Enter address focuses an empty field", |f| {
        f.count(input, frame::rgb(0x19e7f2), 0) > 400 && f.count(open, frame::rgb(0x1266aa), 0) == 0
    });
    address(journey, "///share");
    let feedback = [left + 72, top + 50, 328, 22];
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
    journey.chord(&[], 63); // evdev KEY_F5
    journey.until_frame("Refresh preserves the valid share", |f| {
        f.count(input, frame::rgb(0xeceef2), 32) > 40
            && f.count(open, frame::rgb(0x1266aa), 0) > 1500
    });
}

#[test]
fn network_dialog() {
    stilra_journey::run(
        &NETWORK_DIALOG,
        Options::default(),
        |journey: &mut Journey| {
            let folder = files_a::folder(journey, "NetworkFixture", &["kept-local.txt".into()]);
            let app = files_a::launch(journey, env!("CARGO_BIN_EXE_stilra-files"), &folder, "");
            files_a::listed(journey, app, &folder, 1);
            let content = journey.content("files");
            let [x, y, width, height] = content;
            let card = centered(content, 268);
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
                retry(journey, card, &matched);
            }
            journey.key("Escape");
            {
                let matched = restored(journey, &before, content, areas);
                journey.shot_frame("network-escape-cancelled", &matched);
            }

            open(journey, card);
            let [left, top, w, h] = card;
            files_a::drag(journey, (left + 240, top + 36), (left + 120, top + 116));
            let moved = [left - 120, top + 80, w, h];
            journey.until_frame("Network and its error follow the heading", |frame| {
                service_error(frame, moved) && !service_error(frame, card)
            });
            files_a::click(journey, moved[0] + 436, moved[1] + 46);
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
    risk: "Folding Network hides unrelated bookmarks, Connect is unreachable at minimum sidebar \
           width, or its indented hit area opens a folder instead of network discovery",
    paths: &[
        "packages/stilra-files/sidebar/src",
        "packages/stilra-files/app-nav/src/sidebar.rs",
        "packages/stilra-files/app-nav/src/sidebar",
        "libs/toolkit/ui/lists/src/widgets/section_list.rs",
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
            env!("CARGO_BIN_EXE_stilra-files"),
            &folder,
            "files {\n sidebar-width = 160\n}\n",
        );
        files_a::listed(journey, app, &folder, 1);
        let content = journey.content("files");
        let [x, y, width, height] = content;
        park(journey, content);

        // Only Home and Trash precede Network. The bookmark moves up exactly
        // one row when Connect disappears, keeping its painted label intact.
        let label = [x + 56, y + 256, 84, 24];
        let shifted = [label[0], label[1] - 32, label[2], label[3]];
        let expanded = journey.until_frame("minimum width and visible bookmark", |f| {
            f.count([x + 159, y + 100, 1, 200], frame::rgb(0x715a8b), 0) > 160
                && f.count(label, frame::rgb(0xeceef2), 32) > 20
                && f.count([x + 56, y + 322, 84, 24], frame::rgb(0xeceef2), 40) > 30
        });
        assert!(!files_a::same_within(
            &expanded, label, &expanded, shifted, 12
        ));
        // The narrow label fits before the right margin with no trailing word.
        let ink = frame::rgb(0xeceef2);
        assert!(expanded.count([x + 56, y + 188, 54, 24], ink, 40) > 30);
        assert_eq!(expanded.count([x + 132, y + 188, 10, 24], ink, 40), 0);
        journey.shot("narrow-sidebar");
        files_a::click(journey, x + 70, y + 172);
        journey.until_frame("Network folds independently of Bookmarks", |f| {
            files_a::same_within(&expanded, label, f, shifted, 12)
        });
        journey.shot("network-folded");

        journey.key("Return");
        journey.until_frame("keyboard reopens Network", |f| {
            files_a::same(&expanded, label, f, label)
        });
        journey.key("Down");
        journey.until_frame("keyboard focus moves to Connect", |f| {
            f.count([x + 12, y + 184, 136, 32], frame::rgb(0x19e7f2), 0) > 12
        });

        journey.key("Return");
        let [left, top, ..] = centered(content, 268);
        let input = [left + 24, top + 84, 328, 36];
        let open = [left + 360, top + 84, 96, 36];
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
        files_a::click(journey, x + 76, y + 268);
        files_a::listed(journey, app, &pinned, 0);
    });
}

stilra_journey::catalog!(NETWORK_DIALOG, SIDEBAR_NETWORK);
