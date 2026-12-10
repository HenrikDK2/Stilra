//! What Files puts on the Wayland clipboard: a copied or cut file reaches other programs
//! as a `text/uri-list` of its own path, read here by the real `wl-paste`.

use stilra_journey::files_b::settled;
use stilra_journey::{Clock, Control, Journey, Meta, Options};

const CLIPBOARD_EXPORT: Meta = Meta {
    name: "clipboard_export",
    risk: "Copy or Cut in Files offers no text/uri-list, or one naming another path or an \
           unencoded name, so a paste into another program gets nothing or the wrong file",
    doc: "docs/behavior/behavior-files.md#trash-and-drag-operations",
    paths: &[
        "packages/file-manager/files/src/app",
        "packages/file-manager/files-ops/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/files_cases.py operate (case files-ops): the two wl-paste \
               text/uri-list reads after Ctrl+c and Ctrl+x",
};

/// Runs `wl-paste` for the uri list and returns its stdout once it exits.
fn paste(journey: &mut Journey) -> String {
    let app = journey.launch("wl-paste", &["--type", "text/uri-list"]);
    assert!(journey.until_exit(app), "wl-paste did not finish");

    journey.app(app).log().trim().to_owned()
}

#[test]
fn clipboard_export() {
    stilra_journey::run(
        &CLIPBOARD_EXPORT,
        Options::default(),
        |journey: &mut Journey| {
            let home = journey.home();
            let folder = home.join("Clip");
            std::fs::create_dir_all(&folder).expect("folder");
            // A space and a percent sign: the uri must be encoded, not just prefixed.
            let named = folder.join("my 100% shot.png");
            std::fs::write(&named, "pixels").expect("file");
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

            journey.key("Home");
            journey.key("Ctrl+c");
            settled(journey);
            let expected = "file://".to_owned()
                + &named
                    .to_str()
                    .expect("utf-8")
                    .replace('%', "%25")
                    .replace(' ', "%20");
            assert_eq!(paste(journey), expected, "Ctrl+c exports the file");

            journey.key("Ctrl+x");
            settled(journey);
            assert_eq!(paste(journey), expected, "Ctrl+x exports the file");
        },
    );
}

stilra_journey::catalog!(CLIPBOARD_EXPORT);
