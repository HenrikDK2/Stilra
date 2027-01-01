//! Files context menu geometry: a rounded card at the pointer with inset, neutrally tinted
//! rows, and an Open With submenu that opens beside it, sized to its rows, with a divider
//! above "Other application", and that survives a press that is cancelled by leaving.

use stilra_journey::files_a::{self, pixel};
use stilra_journey::files_b::{settled, solid_png};
use stilra_journey::{BUTTON_LEFT, BUTTON_RIGHT, Frame, Journey, Meta, Options, frame};

const INSPECT_MENU: Meta = Meta {
    name: "inspect_menu",
    risk: "The context menu paints square corners or full-bleed rows, hovers a row in the \
           accent colour, opens the Open With submenu detached, mis-sized or without its \
           divider, or closes it when a press on its parent row is cancelled",
    doc: "docs/usage/files.md#opening-files",
    paths: &[
        "packages/stilra-files/menu/src",
        "packages/stilra-files/app-ops/src/menu",
        "packages/stilra-files/app-state/src/menu",
        "libs/toolkit/ui/src/widgets/menu",
    ],
    replaces: "python journey files_views.py inspect_menu (case files-views menu geometry)",
    ..Meta::DEFAULT
};

/// `popover` of the fixture theme, the menu card.
const CARD: [u8; 3] = [73, 51, 102];
/// `accent` of the fixture theme.
const ACCENT: [u8; 3] = [18, 102, 170];
/// The pointer of the right click, which the menu opens at (output scale 1).
const POINTER: (i32, i32) = (600, 106);
/// Where the submenu's card starts below the pointer, and a column inside it.
const CHILD_DROP: i32 = 37;
const CHILD_COLUMN: i32 = 1000;

/// The `key=value` number of the newest `files-menu-ready` line with `child`.
fn menu_size(journey: &mut Journey, app: usize, child: bool, key: &str) -> Option<i32> {
    let log = String::from_utf8_lossy(&journey.app(app).log_bytes()).into_owned();
    let tag = format!("child={child}");
    let line = log
        .lines()
        .rev()
        .find(|line| line.starts_with("files-menu-ready") && line.contains(&tag))?;

    line.split_whitespace()
        .find_map(|field| field.strip_prefix(&format!("{key}=")))?
        .parse()
        .ok()
}

fn opens(journey: &mut Journey, app: usize) -> usize {
    String::from_utf8_lossy(&journey.app(app).log_bytes())
        .matches("child=true")
        .count()
}

fn color(frame: &Frame, x: i32, y: i32) -> [u8; 3] {
    pixel(frame, x, y)
}

/// The card is a rounded surface exactly as wide as the menu says.
fn check_card(shown: &Frame, baseline: &Frame, width: i32) {
    let (left, top) = POINTER;
    assert_eq!(
        color(shown, left + 22, top + 55),
        CARD,
        "the card holds the menu"
    );
    assert_eq!(
        color(shown, left + width - 12, top + 55),
        CARD,
        "the card spans its width"
    );
    assert_eq!(
        color(shown, left + width + 12, top + 65),
        color(baseline, left + width + 12, top + 65),
        "the card ends at its width"
    );
    assert_ne!(
        color(shown, left + 7, top + 7),
        CARD,
        "the card has rounded corners"
    );
    assert_eq!(
        color(shown, left + 22, top + 22),
        CARD,
        "the card fills inside the corner"
    );
}

/// A hovered row is a neutral tint, inset from the card edge, never the accent.
fn check_hover(journey: &mut Journey) {
    journey.pointer_to(800.0, 206.0);
    let hover = journey.until_frame("the Cut row hover", |f| color(f, 800, 206) != CARD);
    let tint = color(&hover, 800, 206);
    assert!(
        frame::distance(tint, ACCENT) > 40,
        "hover is neutral, not the accent: {tint:?}"
    );
    assert_eq!(
        color(&hover, POINTER.0 + 10, 206),
        CARD,
        "the hover row is inset from the card"
    );
}

/// The submenu is beside the card, fits its rows, has the divider and nothing below it.
fn check_submenu(journey: &mut Journey, app: usize, baseline: &Frame) -> i32 {
    journey.pointer_to(680.0, 166.0);
    journey.until("the Open With submenu", |j| {
        menu_size(j, app, true, "height").is_some()
    });
    settled(journey);
    let child = menu_size(journey, app, true, "height").expect("submenu height");
    assert!(
        child >= 16 + 32 * 2 + 8,
        "the submenu fits its rows: {child}"
    );
    let open = journey.frame();
    let top = POINTER.1 + CHILD_DROP;
    assert_eq!(color(&open, CHILD_COLUMN, top + 4), CARD, "submenu card");
    let below = top + child + 16;
    assert!(
        frame::distance(
            color(&open, CHILD_COLUMN, below),
            color(baseline, CHILD_COLUMN, below)
        ) <= 4,
        "nothing is painted under the submenu"
    );
    let divider = (top + child - 60..top + child - 20).any(|y| {
        let (near, far) = (color(&open, 920, y), color(&open, CHILD_COLUMN, y));
        near == far && i32::from(near[0]) >= i32::from(CARD[0]) + 15
    });
    assert!(
        divider,
        "the submenu has a divider above Other application (height {child})"
    );

    top
}

#[test]
fn inspect_menu() {
    stilra_journey::run(
        &INSPECT_MENU,
        Options::default(),
        |journey: &mut Journey| {
            let folder = journey.home().join("Pics");
            std::fs::create_dir_all(&folder).expect("folder");
            std::fs::write(folder.join("A.png"), solid_png(0xeb15a1)).expect("image");
            // The harness hides the host's applications, so the case installs the two
            // handlers its submenu lists.
            let data = std::env::var_os("XDG_DATA_HOME").expect("case data home");
            let apps = std::path::Path::new(&data).join("applications");
            std::fs::create_dir_all(&apps).expect("applications dir");
            for name in ["Viewer One", "Viewer Two"] {
                let entry = format!(
                    "[Desktop Entry]\nType=Application\nName={name}\nExec=true %f\nMimeType=image/png;\n"
                );
                let file = format!("{}.desktop", name.to_lowercase().replace(' ', "-"));
                std::fs::write(apps.join(file), entry).expect("desktop entry");
            }
            let app = files_a::launch(journey, env!("CARGO_BIN_EXE_stilra-files"), &folder, "");
            files_a::until_logged(journey, app, "files-idle");
            journey.pointer_to(120.0, 380.0);
            settled(journey);
            let baseline = journey.frame();

            journey.pointer_to(POINTER.0, POINTER.1);
            journey.frames(1);

            for down in [true, false] {
                journey.button(BUTTON_RIGHT, down);
            }

            journey.until("the context menu", |j| {
                menu_size(j, app, false, "width").is_some()
            });
            settled(journey);
            let width = menu_size(journey, app, false, "width").expect("menu width");
            check_card(&journey.frame(), &baseline, width);
            check_hover(journey);
            let top = check_submenu(journey, app, &baseline);

            // A press on Open With that is cancelled by leaving it neither closes nor reopens the
            // submenu.
            let before = opens(journey, app);
            journey.button(BUTTON_LEFT, true);
            journey.frames(2);
            journey.pointer_to(680.0, 120.0);
            journey.button(BUTTON_LEFT, false);
            settled(journey);
            assert_eq!(
                color(&journey.frame(), CHILD_COLUMN, top + 4),
                CARD,
                "the submenu stays open"
            );
            assert_eq!(opens(journey, app), before, "the submenu was not reopened");
        },
    );
}

stilra_journey::catalog!(INSPECT_MENU);
