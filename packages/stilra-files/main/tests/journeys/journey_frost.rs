//! Check both window surfaces while an open Properties dialog is idle.

use stilra_journey::{Control, Meta, Options, Pixels, files_a, files_b, frame};

const FILES_FROST: Meta = Meta {
    name: "files_frost",
    risk: "Glass samples hidden wallpaper or Properties ignores an appearance change",
    doc: "docs/usage/files.md#opening-files",
    paths: &[
        "packages/stilra-files/main/src/app",
        "libs/facade/app/surfaces/src/widget_surface.rs",
        "libs/facade/app/surfaces/src/frost.rs",
        "libs/toolkit/color/src/theme.rs",
        "packages/stilra-wm/main/src/render/effects",
        "packages/stilra-wm/gpu-scene/src/scene.rs",
        "packages/stilra-wm/scene/src",
        "packages/stilra-wm/state/src",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

#[test]
fn files_frost() {
    let options = Options {
        config: "theme {\n desktop-background = #ffffff\n}\napp files {\n floating = yes\n}\n"
            .into(),
        ..Options::default()
    };

    stilra_journey::run(&FILES_FROST, options, |j| {
        let lower = j.add_client();
        j.client(lower).create_window("opaque", 0xff0000);
        j.until("the red window to cover the desktop", |j| {
            j.windows().len() == 1
        });

        let folder = files_a::folder(j, "Downloads", &[]);
        std::fs::create_dir(folder.join("Archive")).expect("test folder");
        let files =
            files_a::FilesFixture::system(env!("CARGO_BIN_EXE_stilra-files")).launch(j, &folder);
        let app = files.app;
        files_a::listed(j, app, &folder, 1);
        j.key("Home");
        files_b::open_properties(j, app);
        j.key("Ctrl+Shift+Tab");
        files_a::until_logged(j, app, "files-properties-frame tab=Storage");

        // Empty areas below the single list entry and the Storage details.
        // Files sees the red window. Properties sees Files, never the white desktop.
        let list = [1020, 650, 16, 16];
        let storage = [640, 650, 16, 16];
        j.until_frame("default glass on Files and Properties", |f| {
            f.uniform(list, frame::rgb(0x25141a), 2) && f.uniform(storage, frame::rgb(0x15161c), 2)
        });

        let opaque = "animations = off\nfiles {\n translucent = no\n}\n";
        files.replace_settings(&format!("{opaque}{}", files_a::THEME));
        j.until_frame(
            "both windows adopt the opaque popover colour without input",
            |f| {
                f.uniform(list, frame::rgb(0x493366), 0)
                    && f.uniform(storage, frame::rgb(0x493366), 0)
            },
        );
    });
}

stilra_journey::catalog!(FILES_FROST);
