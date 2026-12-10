//! Seek finds a folder by name (home, Steam game, extra Steam library) and never
//! offers a folder under an unrelated hidden tree.

use std::path::Path;
use stilra_journey::panel::{
    card_flat, card_pixel, mark, open_seek, recording_handler, write, xdg,
};

use stilra_journey::{Clock, Journey, Meta, Options};

const SEEK_FOLDERS: Meta = Meta {
    name: "seek_folders",
    risk: "Seek opens the wrong folder or none for a name typed from home, a Steam game or \
           an extra Steam library, or lists a folder inside an unrelated hidden tree",
    doc: "docs/behavior/behavior-capture.md#seek",
    paths: &["packages/launcher/stilra-seek", "libs/services/desktop"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/seek_folders.py open_result and hidden-tree steps",
};

const SEEK_EXE: &str = env!("CARGO_BIN_EXE_stilra-seek");

fn open_result(journey: &mut Journey, opened: &Path, query: &str, folder: &Path) {
    let _ = std::fs::remove_file(opened);
    let seek = open_seek(journey, SEEK_EXE);
    journey.text(query);
    journey.until_frame(&format!("a result for {query}"), |f| mark(f, 0));
    journey.key("Return");
    assert!(journey.until_exit(seek), "Seek exits after opening {query}");
    journey.until(&format!("the handler to receive {query}"), |_| {
        opened.exists()
    });
    assert_eq!(
        std::fs::read_to_string(opened).unwrap(),
        folder.to_string_lossy(),
        "{query} opens its folder"
    );
}

#[test]
fn seek_folders() {
    stilra_journey::run(
        &SEEK_FOLDERS,
        Options::default(),
        |journey: &mut Journey| {
            let home = journey.home();
            let steam = xdg("XDG_DATA_HOME").join("Steam/steamapps");
            let library = home.join(".extra Steam");
            let documents = home.join("Documents/Stilra");
            let game = steam.join("common/FFXIPAL");
            let extra = library.join("steamapps/common/Crystal Archive");

            for folder in [
                &documents,
                &game,
                &extra,
                &home.join(".private/Seek Secret"),
            ] {
                std::fs::create_dir_all(folder).unwrap();
            }

            let vdf = format!(
                "\"libraryfolders\" {{ \"1\" {{ \"path\" \"{}\" }} }}",
                library.display()
            );
            write(&steam, "libraryfolders.vdf", &vdf);
            write(&home.join("Documents"), "ffxi notes.txt", "");
            let opened = recording_handler(journey, "folder", "inode/directory");

            for (query, folder) in [
                ("Documents/Stilra", &documents),
                ("ffxi", &game),
                ("crystal archive", &extra),
            ] {
                open_result(journey, &opened, query, folder);
            }

            // A visible sibling proves the result snapshot arrived without the secret.
            std::fs::create_dir_all(home.join("Documents/Seek Public")).unwrap();
            let seek = open_seek(journey, SEEK_EXE);
            journey.text("seek");
            let frame = journey.until_frame("the visible seek folder", |f| mark(f, 0));
            let background = card_pixel(&frame, (300, 255));
            assert!(
                card_flat(&frame, (100, 160, 300, 20), background),
                "only Seek Public matches; the hidden Seek Secret is not listed"
            );
            journey.key("Escape");
            assert!(journey.until_exit(seek));
        },
    );
}

stilra_journey::catalog!(SEEK_FOLDERS);
