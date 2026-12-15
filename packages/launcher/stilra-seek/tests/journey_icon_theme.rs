//! Seek's first result row already draws the installed icon theme, never its built-in glyph.
use stilra_journey::icon_theme::install_icon_theme;
use stilra_journey::panel::{card_pixel, mark, open_seek, write, xdg};
use stilra_journey::{Clock, Journey, Meta, Options, frame};

const FIRST_ROW: Meta = Meta {
    name: "first_row_icon_theme",
    risk: "Seek shows its first result row with the built-in launcher glyph and swaps in the \
           installed icon theme a moment later",
    doc: "docs/usage/capture.md#seek",
    paths: &["packages/launcher/stilra-seek", "libs/toolkit/icons/src"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

const ICON: u32 = 0xe0206a;
/// Inside the first row's icon, clear of its edges.
const SPOT: (i32, i32) = (38, 98);

#[test]
fn first_row_icon_theme() {
    stilra_journey::run(&FIRST_ROW, Options::default(), |journey: &mut Journey| {
        install_icon_theme(&[("apps", "journey-themed", ICON)]);
        write(
            &xdg("XDG_DATA_HOME").join("applications"),
            "000-journey-themed.desktop",
            "[Desktop Entry]\nType=Application\nName=Journey Themed\nIcon=journey-themed\nExec=true\n",
        );
        open_seek(journey, env!("CARGO_BIN_EXE_stilra-seek"));
        journey.text("journey themed");
        let first = journey.until_frame("the first result row", |f| {
            mark(f, 0) || card_pixel(f, SPOT) == frame::rgb(ICON)
        });
        journey.shot_frame("first-row", &first);

        assert_eq!(
            card_pixel(&first, SPOT),
            frame::rgb(ICON),
            "the first result row shows the themed icon"
        );
    });
}

stilra_journey::catalog!(FIRST_ROW);
