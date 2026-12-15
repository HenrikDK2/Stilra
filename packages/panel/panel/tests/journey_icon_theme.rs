//! The panel's first frame already draws the installed icon theme on its dock tiles.
use stilra_journey::icon_theme::install_icon_theme;
use stilra_journey::panel::{panel_control, xdg};
use stilra_journey::{Clock, Control, Journey, Meta, Options};

const FIRST_FRAME: Meta = Meta {
    name: "first_frame_icon_theme",
    risk: "the panel presents its first frame with the initial letter on a dock tile and swaps in \
           the installed icon theme a moment later",
    doc: "docs/usage/panel.md",
    paths: &[
        "packages/panel/panel/src/render/screen",
        "libs/toolkit/icons/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

const ICON: u32 = 0xe0206a;
/// The middle of the only pinned app's tile.
const TILE: (usize, usize) = (36, 102);

#[test]
fn first_frame_icon_theme() {
    let options = Options {
        config: panel_control(),
        ..Options::default()
    };

    stilra_journey::run(&FIRST_FRAME, options, |journey: &mut Journey| {
        install_icon_theme(&[("apps", "journey-themed", ICON)]);
        let applications = xdg("XDG_DATA_HOME").join("applications");
        std::fs::create_dir_all(&applications).expect("create the applications directory");
        std::fs::write(
            applications.join("journey-themed.desktop"),
            "[Desktop Entry]\nType=Application\nName=Themed\nExec=true\nIcon=journey-themed\n",
        )
        .expect("write the desktop entry");
        let settings = xdg("XDG_CONFIG_HOME").join("stilra");
        std::fs::create_dir_all(&settings).expect("create the config directory");
        std::fs::write(
            settings.join("config"),
            "panel {\n dock = journey-themed.desktop\n}\n",
        )
        .expect("pin the app in the dock");

        let blank = journey.frame();
        journey.launch(env!("CARGO_BIN_EXE_panel"), &[]);
        let first = journey.until_frame("the first panel frame with the dock tile", |f| {
            f.rgb(30, TILE.1) != blank.rgb(30, TILE.1)
        });
        journey.shot_frame("first-frame", &first);

        assert_eq!(
            first.rgb(TILE.0, TILE.1),
            stilra_journey::frame::rgb(ICON),
            "the first panel frame shows the themed icon"
        );
    });
}

stilra_journey::catalog!(FIRST_FRAME);
