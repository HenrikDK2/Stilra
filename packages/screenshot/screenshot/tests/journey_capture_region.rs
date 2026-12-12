//! A drag pressed right after the screenshot overlay maps selects that region,
//! and Ctrl+S exports exactly those output pixels as a private PNG.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use stilra_journey::{BUTTON_LEFT, Clock, Control, Input, Journey, Meta, Options};

const CAPTURE_REGION: Meta = Meta {
    name: "capture_region",
    risk: "the first drag after the screenshot overlay maps is lost or resized, or Ctrl+S \
           exports a PNG of the wrong size, overlay pixels instead of the output, or with \
           loose permissions",
    doc: "docs/behavior/behavior-capture.md#screenshots",
    paths: &[
        "packages/screenshot/screenshot",
        "packages/screenshot/editor/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey screenshot.py first_drags (case screenshot-region, step 'send \
               first press and drag immediately after each screenshot map')",
};

/// The Python journey's drag start, in output pixels at scale 1. The end is 700, not
/// the Python 690: the fixture pointer maps raw 690 back to 689.9999 on a 1280 px
/// output (690 / 1279 * 1279), which the editor floors to 689.
const FROM: (f64, f64) = (230.0, 230.0);
const TO: (f64, f64) = (700.0, 480.0);

fn pointer(journey: &mut Journey, (x, y): (f64, f64)) {
    journey.input(Input::PointerTo { x, y });
}

fn button(journey: &mut Journey, down: bool) {
    journey.input(Input::Button {
        code: BUTTON_LEFT,
        down,
    });
}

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
    // Print hands wm's own trusted socket to the editor. The harness creates the
    // editor's socket pair in this process, so its connect-time origin is this test
    // binary: the documented `share-direct` app rule names that executable instead.
    let exe = std::env::current_exe().expect("test binary path");
    let name = exe.to_string_lossy();
    Options {
        config: format!("app {name} {{\n share-direct = allow\n}}\n"),
        ..Options::default()
    }
}

#[test]
fn capture_region() {
    stilra_journey::run(&CAPTURE_REGION, options(), |journey| {
        let folder = journey.home().join("Pictures/Screenshots");
        pointer(journey, FROM);
        let before = journey.frame();
        let editor = journey.launch(env!("CARGO_BIN_EXE_screenshot"), &[]);

        journey.until("the screenshot overlay to map", |journey| {
            journey.layer("screenshot").is_some()
        });
        button(journey, true);
        pointer(journey, TO);
        button(journey, false);
        journey.key("Ctrl+s");

        let mut path = None;
        journey.until("the screenshot PNG", |_| {
            path = exported(&folder);
            path.is_some()
        });
        assert!(journey.until_exit(editor), "the editor exits cleanly");

        let path = path.expect("the exported PNG");
        let mode = std::fs::metadata(&path)
            .expect("stat png")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "the export is private");

        let png =
            stilra_image::decode(&std::fs::read(&path).expect("read png")).expect("decode png");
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
    });
}

const CAPTURE_HISTORY: Meta = Meta {
    name: "capture_history",
    risk: "choosing a mark's current color consumes Undo, or clicking an effect without a \
           drag loses the mark waiting for Redo",
    doc: "docs/behavior/behavior-capture.md#screenshots",
    paths: CAPTURE_REGION.paths,
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

#[test]
fn capture_history() {
    use stilra_journey::{Frame, Pixels, panel::click};

    stilra_journey::run(&CAPTURE_HISTORY, options(), |journey| {
        pointer(journey, FROM);
        journey.launch(env!("CARGO_BIN_EXE_screenshot"), &[]);
        journey.until("the screenshot overlay", |j| {
            j.layer("screenshot").is_some()
        });
        button(journey, true);
        pointer(journey, TO);
        button(journey, false);

        let amber = |f: &Frame, area| {
            f.pixels(area)
                .any(|(_, _, [r, g, b])| r > 200 && g > 110 && b < 80)
        };
        let rectangle = |f: &Frame| amber(f, [370, 276, 12, 8]);
        click(journey, (436, 752), BUTTON_LEFT); // Rectangle
        pointer(journey, (320., 280.));
        button(journey, true);
        pointer(journey, (480., 390.));
        button(journey, false);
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
        journey.key("Escape");
    });
}

stilra_journey::catalog!(CAPTURE_REGION, CAPTURE_HISTORY);
