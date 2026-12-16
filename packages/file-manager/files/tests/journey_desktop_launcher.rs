//! Exercise the real listing worker, double-click and application launch.
use std::os::unix::fs::PermissionsExt;
use stilra_journey::{
    Clock, Control, Journey, Meta, Options, Pixels, files_a, files_b, frame, panel::xdg,
};

const LAUNCHER: Meta = Meta {
    name: "desktop_launcher",
    risk: "Files treats all desktop launchers as documents, shares their icons or passes the launcher as a document",
    doc: "docs/usage/files.md#opening-files",
    paths: &[
        "packages/file-manager/files-ops/src/launcher.rs",
        "packages/file-manager/files/src/app/grid",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

#[test]
fn desktop_launcher() {
    stilra_journey::run(&LAUNCHER, Options::default(), |journey: &mut Journey| {
        let data = xdg("XDG_DATA_HOME");
        let folder = data.join("applications");
        let icons = data.join("pixmaps");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&icons).unwrap();
        let marker = journey.home().join("launched");
        for (name, color) in [("alpha", 0xeb15a1), ("beta", 0x14ef71)] {
            let icon = format!("journey-{name}");
            std::fs::write(icons.join(format!("{icon}.png")), files_b::solid_png(color)).unwrap();
            std::fs::write(folder.join(format!("{name}.desktop")), format!(
                "[Desktop Entry]\nType=Application\nName={name}\nIcon={icon}\nExec=sh -c \"echo $0-$# > '{}'\" %c %U\n", marker.display()
            )).unwrap();
        }
        let app = files_a::launch(journey, env!("CARGO_BIN_EXE_files"), &folder, "");
        files_a::until_logged(journey, app, "files-idle");
        for view in ["Ctrl+2", "Ctrl+1"] {
            journey.key(view);
            journey.until_frame("two distinct launcher icons", |f| {
                let area = [0, 0, f.width as i32, f.height as i32];
                [0xeb15a1, 0x14ef71]
                    .iter()
                    .all(|color| f.rows_with_run(area, frame::rgb(*color), 3, 8).len() >= 4)
            });
        }
        files_b::settled(journey);
        assert!(!marker.exists());
        files_a::click(journey, 600, 106);
        files_a::click(journey, 600, 106);
        journey.until("launcher to run without document arguments", |_| {
            marker.exists()
        });
        assert_eq!(std::fs::read_to_string(marker).unwrap().trim(), "alpha-0");
    });
}

const COPIED: Meta = Meta {
    name: "copied_launcher",
    risk: "Opening a copied launcher runs an untrusted command before confirmation",
    paths: &["packages/file-manager/files/src/app/ops_ui/dialog/confirm.rs"],
    ..LAUNCHER
};

#[test]
fn copied_launcher() {
    stilra_journey::run(&COPIED, Options::default(), |journey: &mut Journey| {
        let folder = journey.home().join("Downloads");
        std::fs::create_dir_all(&folder).unwrap();
        let marker = journey.home().join("accepted");
        let entry = folder.join("copy.desktop");
        std::fs::write(
            &entry,
            format!(
                "[Desktop Entry]\nType=Application\nName=Copied\nExec=touch \"{}\"\n",
                marker.display()
            ),
        )
        .unwrap();
        // Archives and removable volumes keep or fake the execute bit.
        std::fs::set_permissions(&entry, std::fs::Permissions::from_mode(0o755)).unwrap();
        let app = files_a::launch(journey, env!("CARGO_BIN_EXE_files"), &folder, "");
        files_a::until_logged(journey, app, "files-idle");
        files_b::settled(journey);
        let before = journey.frame();
        let center = [480, 300, 300, 170];
        files_a::click(journey, 600, 106);
        files_a::click(journey, 600, 106);
        journey.until_frame("confirmation", |now| {
            frame::max_difference(&before, now, center) > 30
        });
        assert!(!marker.exists());
        journey.key("Return");
        journey.until_frame("cancel by default", |now| {
            frame::max_difference(&before, now, center) < 10
        });
        assert!(!marker.exists());
        journey.key("Return");
        journey.until_frame("ask again", |now| {
            frame::max_difference(&before, now, center) > 30
        });
        journey.key("Tab");
        journey.key("Return");
        journey.until("confirmed launch", |_| marker.exists());
    });
}

const SCRIPT: Meta = Meta {
    name: "executable_script",
    risk: "Opening any file with an execute bit runs it without asking",
    paths: &["packages/file-manager/files/src/app/ops_ui/dialog/confirm.rs"],
    ..LAUNCHER
};

#[test]
fn executable_script() {
    stilra_journey::run(&SCRIPT, Options::default(), |journey: &mut Journey| {
        let folder = journey.home().join("Downloads");
        std::fs::create_dir_all(&folder).unwrap();
        let marker = journey.home().join("ran");
        let script = folder.join("tool.sh");
        std::fs::write(&script, format!("#!/bin/sh\n: > '{}'\n", marker.display())).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let app = files_a::launch(journey, env!("CARGO_BIN_EXE_files"), &folder, "");
        files_a::until_logged(journey, app, "files-idle");
        files_b::settled(journey);
        let before = journey.frame();
        let center = [480, 300, 300, 170];
        files_a::click(journey, 600, 106);
        files_a::click(journey, 600, 106);
        journey.until_frame("confirmation", |now| {
            frame::max_difference(&before, now, center) > 30
        });
        assert!(!marker.exists());
        journey.key("Return");
        journey.until_frame("cancel by default", |now| {
            frame::max_difference(&before, now, center) < 10
        });
        assert!(!marker.exists());
        journey.key("Return");
        journey.until_frame("ask again", |now| {
            frame::max_difference(&before, now, center) > 30
        });
        journey.key("Tab");
        journey.key("Return");
        journey.until("confirmed run", |_| marker.exists());
    });
}

stilra_journey::catalog!(LAUNCHER, COPIED, SCRIPT);
