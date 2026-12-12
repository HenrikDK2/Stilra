//! Files browsing: open a folder from the listing, bookmark it with Ctrl+D (the GTK bookmarks
//! file names it by URI and a collapsing sidebar section never rewrites it), see the
//! image's thumbnail in the list and grid views, and find the cached thumbnail private.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use stilra_journey::files_a;
use stilra_journey::files_b::{settled, solid_png};
use stilra_journey::panel::xdg;
use stilra_journey::{Clock, Control, Frame, Journey, Meta, Options, Pixels, frame};

const BROWSE: Meta = Meta {
    name: "browse",
    risk: "Opening a folder lists the wrong place, Ctrl+D bookmarks the wrong path or not at \
           all, collapsing a sidebar section rewrites the bookmarks or leaves its rows, an image \
           has no thumbnail in the list or grid, or its cached thumbnail is readable by others",
    doc: "docs/behavior/behavior-files.md#navigation-and-devices",
    paths: &[
        "packages/file-manager/files/src/app/sidebar",
        "packages/file-manager/files/src/app/navigation",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey files_sidebar.py browse and inspect_sidebar (case files-sidebar)",
};

/// The thumbnail's colour (`solid_png(0xeb15a1)`).
const THUMBNAIL: [u8; 3] = [235, 21, 161];
/// The listing's first row and the grid's first tile, in a 1280x800 output.
const FIRST_ROW: [i32; 4] = [242, 86, 120, 44];
const FIRST_TILE: [i32; 4] = [242, 86, 200, 200];
/// The Places rows below their header (the header itself takes hover and focus marks).
const SIDEBAR: [i32; 4] = [14, 94, 216, 92];

fn shows_thumbnail(frame: &Frame, rect: [i32; 4]) -> bool {
    frame.count(rect, THUMBNAIL, 4) >= 8
}

/// A cached thumbnail: a file in a two-character bucket of the thumbnail store.
fn is_blob(path: &str, store: &Path) -> bool {
    let path = Path::new(path);
    let bucket = path
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str());

    path.is_file()
        && path.parent().and_then(Path::parent) == Some(store)
        && bucket.is_some_and(|n| n.len() == 2)
}

fn walk(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();

    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        found.push(format!("{}", path.display()));

        if path.is_dir() {
            found.extend(walk(&path));
        }
    }

    found
}

#[test]
fn browse() {
    stilra_journey::run(&BROWSE, Options::default(), |journey: &mut Journey| {
        let pictures = journey.home().join("Pictures");
        std::fs::create_dir_all(&pictures).expect("folder");
        std::fs::write(pictures.join("shot.png"), solid_png(0xeb15a1)).expect("image");
        let home = journey.home();
        let app = files_a::launch(journey, env!("CARGO_BIN_EXE_files"), &home, "");
        files_a::listed_dir(journey, app, &home);
        settled(journey);
        journey.shot("home");

        journey.key("Home");
        journey.key("Return");
        files_a::listed_dir(journey, app, &pictures);
        settled(journey);
        let uri = stilra_os::file_uri::encode(&pictures);
        journey.until_frame("the image's thumbnail in the list", |f| {
            shows_thumbnail(f, FIRST_ROW)
        });

        // Ctrl+D writes the folder as a file URI, once; collapsing and reopening Places
        // changes the sidebar and back, and leaves the bookmarks file alone.
        let bookmarks = xdg("XDG_CONFIG_HOME").join("gtk-3.0/bookmarks");
        journey.key("Ctrl+d");
        journey.until("the bookmarks file to name the folder", |_| {
            std::fs::read_to_string(&bookmarks).is_ok_and(|text| text.contains(&uri))
        });
        let contents = std::fs::read(&bookmarks).expect("bookmarks");
        settled(journey);
        let expanded = journey.frame();
        files_a::click(journey, 100, 77);
        let collapsed = journey.until_frame("the Places section to collapse", |f| {
            frame::max_difference(&expanded, f, SIDEBAR) > 20
        });
        settled(journey);
        files_a::click(journey, 100, 77);
        journey.until_frame("the Places section to reopen", |f| {
            frame::max_difference(&expanded, f, SIDEBAR) == 0
        });
        assert!(frame::max_difference(&expanded, &collapsed, SIDEBAR) > 20);
        assert_eq!(
            std::fs::read(&bookmarks).expect("bookmarks"),
            contents,
            "bookmarks rewritten"
        );

        // The grid shows the thumbnail too; the cached copy is private to the user.
        journey.key("Ctrl+2");
        journey.until_frame("the thumbnail in the grid", |f| {
            shows_thumbnail(f, FIRST_TILE)
        });
        journey.key("Ctrl+1");
        journey.until_frame("the thumbnail back in the list", |f| {
            shows_thumbnail(f, FIRST_ROW)
        });
        let thumbs = xdg("XDG_CACHE_HOME").join("wm/files/thumbs");
        let blobs: Vec<_> = walk(&thumbs)
            .into_iter()
            .filter(|p| is_blob(p, &thumbs))
            .collect();
        assert!(!blobs.is_empty(), "the image was cached as a thumbnail");

        for blob in &blobs {
            let mode = std::fs::metadata(blob)
                .expect("thumbnail")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "{blob} is private");
        }
    });
}

const USER_DIRS: Meta = Meta {
    name: "configured_user_folders",
    risk: "Escaped names disappear from Places or the location bar opens an outdated XDG folder",
    doc: "docs/behavior/behavior-files.md#navigation-and-devices",
    paths: &[
        "libs/platform/os/src/xdg.rs",
        "packages/file-manager/files-ops/src/places.rs",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

#[test]
fn configured_user_folders() {
    stilra_journey::run(&USER_DIRS, Options::default(), |journey: &mut Journey| {
        let home = journey.home();
        let desktop = home.join(r#"Desk #1 "Work""#);
        let downloads = home.join("Receipts");
        std::fs::create_dir(&desktop).expect("desktop");
        std::fs::create_dir(&downloads).expect("downloads");
        std::fs::write(desktop.join("photo.png"), solid_png(0xeb15a1)).expect("image");
        std::fs::write(
            xdg("XDG_CONFIG_HOME").join("user-dirs.dirs"),
            r#"XDG_DESKTOP_DIR="$HOME/Desk #1 \"Work\""
XDG_DOWNLOAD_DIR="$HOME/"
XDG_DOWNLOAD_DIR="$HOME/Receipts" # updated
XDG_DOWNLOAD_DIR="relative"
"#,
        )
        .expect("user directories");
        let app = files_a::launch(journey, env!("CARGO_BIN_EXE_files"), &home, "");
        files_a::listed_dir(journey, app, &home);
        settled(journey);

        // Desktop follows Home in Places.
        files_a::click(journey, 100, 140);
        journey.until_frame("photo from the configured desktop", |frame| {
            shows_thumbnail(frame, FIRST_ROW)
        });
        journey.shot("desktop-place");

        journey.key("Ctrl+l");
        journey.key("Ctrl+a");
        journey.key("Shift+4");
        journey.text("XDG_DOWNLOAD_DIR");
        journey.key("Return");
        files_a::listed(journey, app, &downloads, 0);
    });
}

const COMPLETE: Meta = Meta {
    name: "complete_directory",
    risk: "Tab discards the edited location instead of completing the only matching directory",
    doc: "docs/behavior/behavior-files.md#navigation-and-devices",
    paths: &[
        "packages/file-manager/files/src/app/pathbar",
        "packages/file-manager/files/src/app/input",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

#[test]
fn complete_directory() {
    stilra_journey::run(&COMPLETE, Options::default(), |journey: &mut Journey| {
        let home = journey.home();
        let folder = home.join("Project photos");
        std::fs::create_dir(&folder).expect("folder");
        std::fs::write(home.join("Project notes.txt"), "").expect("file");
        std::fs::write(folder.join("photo.png"), solid_png(0xeb15a1)).expect("image");
        let app = files_a::launch(journey, env!("CARGO_BIN_EXE_files"), &home, "");
        files_a::listed_dir(journey, app, &home);
        journey.key("Ctrl+l");
        journey.key("Ctrl+a");
        journey.key("Shift+4");
        journey.text("HOME/Proj");
        journey.key("Tab");
        let completion = format!("files-path-completed path={folder:?}");
        journey.until("Tab to complete the directory", |j| {
            j.app(app).log().contains(&completion)
        });
        journey.key("Return");
        journey.until_frame("photo from the completed directory", |frame| {
            shows_thumbnail(frame, FIRST_ROW)
        });
    });
}

stilra_journey::catalog!(BROWSE, USER_DIRS, COMPLETE);
