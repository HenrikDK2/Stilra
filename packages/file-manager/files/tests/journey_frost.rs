//! Check both window surfaces while an open Properties dialog is idle.

use stilra_journey::{Clock, Control, Meta, Options, Pixels, files_a, frame};

const FILES_FROST: Meta = Meta {
    name: "files_frost",
    risk: "A window shows through Files or open Properties ignores an appearance change",
    doc: "docs/usage/files.md#opening-files",
    paths: &[
        "packages/file-manager/files/src/app",
        "libs/facade/app/src/widget_surface.rs",
        "libs/toolkit/ui/src/widgets/brush.rs",
        "libs/toolkit/color/src/theme.rs",
        "packages/wm/wm/src/render/effects",
        "packages/wm/wm/src/render/gpu/scene.rs",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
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
        j.client(lower).create_window("opaque", 0x000000);
        j.until("the black window to cover the desktop", |j| {
            j.windows().len() == 1
        });

        let folder = files_a::folder(j, "Downloads", &[]);
        std::fs::create_dir(folder.join("Archive")).expect("test folder");
        let config = j.home().join("files-journey.conf");
        std::fs::write(&config, "animations = off\n").expect("default settings");
        let app = j.launch_env(
            env!("CARGO_BIN_EXE_files"),
            &[
                "--config",
                config.to_str().unwrap(),
                folder.to_str().unwrap(),
            ],
            &[("WM_FILES_TRACE", "1")],
        );
        files_a::listed(j, app, &folder, 1);
        j.key("Home");
        j.key("Alt+Return");
        files_a::until_logged(j, app, "files-properties-frame tab=General");
        j.key("Ctrl+Shift+Tab");
        files_a::until_logged(j, app, "files-properties-frame tab=Storage");

        // Empty areas below the single list entry and the Storage details.
        // Each window samples the white desktop independently.
        let list = [1020, 650, 16, 16];
        let storage = [640, 650, 16, 16];
        j.until_frame("default glass on Files and Properties", |f| {
            f.uniform(list, frame::rgb(0x25262c), 2) && f.uniform(storage, frame::rgb(0x25262c), 2)
        });

        let opaque = "animations = off\nfiles {\n translucent = no\n}\n";
        std::fs::write(config, format!("{opaque}{}", files_a::THEME))
            .expect("disable translucency");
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
