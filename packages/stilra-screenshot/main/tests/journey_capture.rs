//! A drag pressed right after the screenshot overlay maps selects that region and Ctrl+S
//! exports exactly those output pixels as a private PNG; then, on the same boot, a second
//! editor keeps Undo and Redo history across color and effect clicks.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use stilra_journey::{BUTTON_LEFT, Control, Journey, Meta, Options};

const CAPTURE_EDITOR: Meta = Meta {
    name: "capture_editor",
    risk: "the first drag after the screenshot overlay maps is lost or resized, Ctrl+S \
           exports a PNG of the wrong size, overlay pixels instead of the output, or with \
           loose permissions, choosing a mark's current color consumes Undo, or clicking an \
           effect without a drag loses the mark waiting for Redo",
    doc: "docs/usage/capture.md#screenshots",
    paths: &[
        "packages/stilra-screenshot/main",
        "packages/stilra-screenshot/editor/src",
    ],
    replaces: "python journey screenshot.py first_drags (case screenshot-region, step 'send \
               first press and drag immediately after each screenshot map')",
    ..Meta::DEFAULT
};

/// The Python journey's drag start, in output pixels at scale 1. The end is 700, not
/// the Python 690: the fixture pointer maps raw 690 back to 689.9999 on a 1280 px
/// output (690 / 1279 * 1279), which the editor floors to 689.
const FROM: (f64, f64) = (230.0, 230.0);
const TO: (f64, f64) = (700.0, 480.0);

/// The one PNG in `folder`, once its atomic rename landed.
fn exported(folder: &Path) -> Option<std::path::PathBuf> {
    let mut pngs = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "png"));
    let first = pngs.next()?;
    assert!(pngs.next().is_none(), "one Ctrl+S exports one PNG");

    Some(first)
}

fn options() -> Options {
    // Print hands wm's own trusted socket to the editor. The compositor's process
    // creates the editor's socket pair, so its connect-time origin is that executable:
    // the documented `share-direct` app rule names it instead.
    let exe = stilra_journey::compositor_exe();
    let name = exe.to_string_lossy();
    Options {
        config: format!("app {name} {{\n share-direct = allow\n}}\n"),
        ..Options::default()
    }
}

#[test]
fn capture_editor() {
    use stilra_journey::{Frame, Pixels, panel::click};

    stilra_journey::run(&CAPTURE_EDITOR, options(), |journey| {
        journey.step("region export");
        let folder = journey.home().join("Pictures/Screenshots");
        journey.pointer_to(FROM.0, FROM.1);
        let before = journey.frame();
        let editor = journey.launch(env!("CARGO_BIN_EXE_stilra-screenshot"), &[]);

        journey.until("the screenshot overlay to map", |journey| {
            journey.layer("screenshot").is_some()
        });
        journey.button(BUTTON_LEFT, true);
        journey.pointer_to(TO.0, TO.1);
        journey.button(BUTTON_LEFT, false);
        journey.key("Ctrl+s");

        let mut path = None;
        journey.until("the screenshot PNG", |_| {
            path = exported(&folder);
            path.is_some()
        });
        assert!(journey.until_exit(editor), "the editor exits cleanly");

        let path = path.expect("the exported PNG");
        verify_region(&path, &before);

        journey.step("undo and redo history");
        journey.pointer_to(FROM.0, FROM.1);
        let editor = journey.launch(env!("CARGO_BIN_EXE_stilra-screenshot"), &[]);
        journey.until("the screenshot overlay", |j| {
            j.layer("screenshot").is_some()
        });
        journey.button(BUTTON_LEFT, true);
        journey.pointer_to(TO.0, TO.1);
        journey.button(BUTTON_LEFT, false);

        let amber = |f: &Frame, area| {
            f.pixels(area)
                .any(|(_, _, [r, g, b])| r > 200 && g > 110 && b < 80)
        };
        let rectangle = |f: &Frame| amber(f, [370, 276, 12, 8]);
        click(journey, (436, 752), BUTTON_LEFT); // Rectangle
        journey.pointer_to(320., 280.);
        journey.button(BUTTON_LEFT, true);
        journey.pointer_to(480., 390.);
        journey.button(BUTTON_LEFT, false);
        journey.until_frame("drawn rectangle", rectangle);

        click(journey, (372, 752), BUTTON_LEFT); // Select
        click(journey, (400, 325), BUTTON_LEFT);
        journey.until_frame("selected mark's amber swatch", |f| {
            amber(f, [382, 625, 8, 8])
        });
        click(journey, (386, 629), BUTTON_LEFT);
        journey.key("Ctrl+z");
        journey.until_frame("one Undo removes the rectangle", |f| !rectangle(f));

        click(journey, (660, 752), BUTTON_LEFT); // Pixelate
        click(journey, (410, 335), BUTTON_LEFT);
        journey.key("Ctrl+Shift+z");
        journey.until_frame("Redo restores the rectangle", rectangle);

        interrupt_crop(journey, rectangle);
        journey.key("Tab");
        journey.key("Return");
        journey.until_frame("Region starts a fresh crop", |f| !rectangle(f));
        journey.key("Escape");
        journey.until_frame("cancel restores the marked crop", rectangle);
        journey.key("Ctrl+z");
        journey.until_frame("the restored mark still has undo history", |f| {
            !rectangle(f)
        });
        journey.key("Escape");
        assert!(journey.until_exit(editor));

        std::fs::rename(path, journey.root().join("region.png")).unwrap();
        window_capture(journey, &folder);
    });
}

fn interrupt_crop(journey: &mut Journey, rectangle: impl Fn(&stilra_journey::Frame) -> bool) {
    use stilra_journey::panel::click;

    // Switch to Region, then Select, with the pointer still dragging a new crop.
    for tabs in [1, 5] {
        click(journey, (404, 752), BUTTON_LEFT); // Crop
        journey.pointer_to(850., 300.);
        journey.button(BUTTON_LEFT, true);
        journey.pointer_to(980., 420.);
        for _ in 0..tabs {
            journey.key("Tab");
        }

        journey.key("Return");
        journey.button(BUTTON_LEFT, false);
        if tabs == 1 {
            journey.until_frame("Region leaves the old crop", |f| !rectangle(f));
            journey.key("Escape");
        }

        journey.until_frame("the interrupted crop keeps the mark", &rectangle);
        journey.key("Ctrl+z");
        journey.until_frame("Undo after interrupting Crop", |f| !rectangle(f));
        journey.key("Ctrl+Shift+z");
        journey.until_frame("Redo after interrupting Crop", &rectangle);
    }

    click(journey, (372, 752), BUTTON_LEFT); // Select resets keyboard focus
}

const CAPTURE_EDITOR_MONITORS: Meta = Meta {
    name: "capture_editor_monitors",
    risk: "with several monitors the editor takes its keys on another monitor than the one \
           in use",
    ..CAPTURE_EDITOR
};

/// Column of the monitor whose editor surface has the keyboard.
fn keyboard_column(journey: &Journey) -> Option<i32> {
    let focused = journey.focused()?;
    let layers = journey.layers();
    let editor = layers.iter().find(|layer| layer.id == focused)?;
    assert_eq!(editor.namespace, "screenshot");
    Some(editor.rect?[0] / editor.rect?[2])
}

#[test]
fn capture_editor_monitors() {
    let options = Options {
        outputs: 3,
        size: (800, 600),
        ..options()
    };
    stilra_journey::run(&CAPTURE_EDITOR_MONITORS, options, |journey| {
        for monitor in 1..=3 {
            journey.key(&format!("Super+{monitor}"));
            let editor = journey.launch(env!("CARGO_BIN_EXE_stilra-screenshot"), &[]);
            journey.until("an overlay on every monitor", |journey| {
                let layers = journey.layers();
                layers
                    .iter()
                    .filter(|l| l.namespace == "screenshot")
                    .count()
                    == 3
            });
            assert_eq!(keyboard_column(journey), Some(monitor - 1));
            journey.key("Escape");
            assert!(journey.until_exit(editor), "the editor exits cleanly");
        }
    });
}

stilra_journey::catalog!(CAPTURE_EDITOR, CAPTURE_EDITOR_MONITORS);

mod window;
use window::window_capture;

fn verify_region(path: &Path, before: &stilra_journey::Frame) {
    let mode = std::fs::metadata(path)
        .expect("stat png")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600, "the export is private");

    let png = stilra_image::decode(&std::fs::read(path).expect("read png")).expect("decode png");
    let (left, top) = (FROM.0 as usize, FROM.1 as usize);
    let size = ((TO.0 - FROM.0) as usize, (TO.1 - FROM.1) as usize);
    assert_eq!(
        (png.width, png.height),
        size,
        "the export covers the dragged region"
    );

    let mut worst = (0, 0, 0);

    for y in 0..png.height {
        for x in 0..png.width {
            let pixel = png.pixels[y * png.width + x];
            let got = [(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8];
            let want = before.rgb(left + x, top + y);
            let off = (0..3).map(|c| got[c].abs_diff(want[c])).max().unwrap_or(0);

            if off > worst.2 {
                worst = (x, y, off);
            }

            assert_eq!(pixel >> 24, 0xff, "opaque at ({x}, {y})");
        }
    }

    assert!(
        worst.2 <= 2,
        "export pixel ({}, {}) differs from the output by {}",
        worst.0,
        worst.1,
        worst.2
    );
}
