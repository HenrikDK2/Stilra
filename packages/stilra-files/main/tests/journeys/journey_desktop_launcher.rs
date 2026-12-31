//! Exercise the real listing worker, double-click and application launch.
use std::os::unix::fs::PermissionsExt;
use stilra_journey::{Journey, Meta, Options, Pixels, files_a, files_b, frame, panel::xdg};

const LAUNCHER_ENTRIES: Meta = Meta {
    name: "launcher_entries",
    risk: "Files treats all desktop launchers as documents, shares their icons \
           or passes the launcher as a document, Opening a copied launcher \
           runs an untrusted command before confirmation, Opening any file \
           with an execute bit runs it without asking",
    doc: "docs/usage/files.md#opening-files",
    paths: &[
        "packages/stilra-files/thumb/src/launcher.rs",
        "packages/stilra-files/app-nav/src/grid",
        "packages/stilra-files/view/src/grid",
        "packages/stilra-files/app-ops/src/ops_ui/dialog/confirm.rs",
        "packages/stilra-files/dialogs/src/dialog/confirm.rs",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

fn desktop_launcher(journey: &mut Journey) {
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
    let app = files_a::launch(journey, env!("CARGO_BIN_EXE_stilra-files"), &folder, "");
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
    // The shell creates the file before it writes the line.
    let mut line = String::new();
    journey.until("launcher to run without document arguments", |_| {
        line = std::fs::read_to_string(&marker).unwrap_or_default();
        line.ends_with('\n')
    });
    assert_eq!(line.trim(), "alpha-0");
}

fn copied_launcher(journey: &mut Journey) {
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
    let app = files_a::launch(journey, env!("CARGO_BIN_EXE_stilra-files"), &folder, "");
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
}

fn executable_script(journey: &mut Journey) {
    let folder = journey.home().join("Scripts");
    std::fs::create_dir_all(&folder).unwrap();
    let marker = journey.home().join("ran");
    let script = folder.join("tool.sh");
    std::fs::write(&script, format!("#!/bin/sh\n: > '{}'\n", marker.display())).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let app = files_a::launch(journey, env!("CARGO_BIN_EXE_stilra-files"), &folder, "");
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
}

#[test]
fn launcher_entries() {
    stilra_journey::run(
        &LAUNCHER_ENTRIES,
        Options::default(),
        |journey: &mut Journey| {
            journey.step("desktop launcher");
            desktop_launcher(journey);
            journey.close_apps("Ctrl+w");
            journey.step("copied launcher");
            copied_launcher(journey);
            journey.close_apps("Ctrl+w");
            journey.step("executable script");
            executable_script(journey);
        },
    );
}

stilra_journey::catalog!(LAUNCHER_ENTRIES);
