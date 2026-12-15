//! What Files puts on the Wayland clipboard: a copied or cut file reaches other programs
//! as a `text/uri-list` of its own path, read here by the real `wl-paste`.

use stilra_journey::{Clock, Control, Journey, Meta, Options, Pixels};
use stilra_journey::{files_a, files_b::settled};

const CLIPBOARD_EXPORT: Meta = Meta {
    name: "clipboard_export",
    risk: "Copy or Cut in Files offers no text/uri-list, or one naming another path or an \
           unencoded name, so a paste into another program gets nothing or the wrong file",
    doc: "docs/usage/files.md#moving-and-deleting",
    paths: &[
        "packages/file-manager/files/src/app",
        "packages/file-manager/files-ops/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey files_cases.py operate (case files-ops): the two wl-paste \
               text/uri-list reads after Ctrl+c and Ctrl+x",
};

/// Runs `wl-paste` for a given MIME type and returns its stdout once it exits.
fn paste(journey: &mut Journey, mime: &str) -> String {
    let app = journey.launch("wl-paste", &["--type", mime]);
    assert!(
        journey.until_exit(app),
        "wl-paste failed: {}",
        journey.app(app).log()
    );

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
            assert_eq!(
                paste(journey, "text/uri-list"),
                expected,
                "Ctrl+c exports the file"
            );

            journey.key("Ctrl+x");
            settled(journey);
            assert_eq!(
                paste(journey, "text/uri-list"),
                expected,
                "Ctrl+x exports the file"
            );
        },
    );
}

const PROPERTY_COPY: Meta = Meta {
    name: "property_copy",
    risk: "Copying the containing folder from Properties leaves a file offer or copies an ellipsis",
    doc: "docs/usage/files.md#opening-files",
    replaces: "",
    ..CLIPBOARD_EXPORT
};

#[test]
fn property_copy() {
    stilra_journey::run(&PROPERTY_COPY, Options::default(), |j| {
        let folder = files_a::folder(
            j,
            "Long parent directory ".repeat(5).trim_end(),
            &["item".into()],
        );
        let app = files_a::launch(j, env!("CARGO_BIN_EXE_files"), &folder, "");
        files_a::listed(j, app, &folder, 1);
        j.key("Home");
        j.key("Ctrl+c");
        files_a::until_logged(j, app, "files-clipboard set");
        assert!(paste(j, "text/uri-list").ends_with("/item"));
        j.key("Alt+Return");
        files_a::until_logged(j, app, "files-properties-frame tab=");
        j.key("Tab");
        j.key("Return");
        j.until_frame("copy status in Properties", |f| {
            f.pixels([800, 88, 58, 26]).any(|(_, _, [r, _, _])| r > 150)
        });
        j.shot("containing-folder");
        assert_eq!(paste(j, "text/plain"), folder.to_str().unwrap());
    });
}

stilra_journey::catalog!(CLIPBOARD_EXPORT, PROPERTY_COPY);
