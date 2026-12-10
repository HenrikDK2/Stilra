//! The embedded Files image viewer: Next and Previous slide the images in their direction,
//! wrap, and a persisted transition (fade or none) decides how the opening image appears.

use stilra_journey::{Clock, Frame, Journey, Meta, Options, Pixels, Rect, files_a};

macro_rules! meta {
    ($const:ident, $name:literal, $risk:literal) => {
        const $const: Meta = Meta {
            name: $name,
            risk: $risk,
            doc: "docs/behavior/behavior-files.md#selection-and-view-geometry",
            paths: &["packages/file-manager/files/src/app", "libs/toolkit/ui"],
            clock: Clock::Virtual,
            full_suite_only: false,
            replaces: "scripts/journey/files_viewer_motion.py (cases files-viewer, files-restart)",
        };
    };
}

meta!(
    SLIDE,
    "viewer_slide",
    "the viewer shows the wrong image or counter on Next/Previous, slides against the \
     navigation direction, leaks images outside its stage, or Next does not wrap"
);
meta!(
    FADE,
    "viewer_fade",
    "a persisted fade transition does not blend the opening image, or slides it sideways"
);
meta!(
    NONE,
    "viewer_none",
    "a persisted none transition still blends or slides the opening image"
);
stilra_journey::catalog!(SLIDE, FADE, NONE);

const COLORS: [[u8; 3]; 4] = [
    [235, 21, 161],
    [17, 211, 87],
    [231, 103, 27],
    [86, 116, 138],
];
const STAGE: [u8; 3] = [24, 24, 24];
/// Never on screen: the "outgoing" colour of an image opening on an empty stage.
const ABSENT: [u8; 3] = [1, 2, 3];

fn folder(journey: &Journey) -> std::path::PathBuf {
    let folder = journey.home().join("viewer-navigation");
    std::fs::create_dir(&folder).expect("fixture folder");

    for (index, color) in COLORS.iter().enumerate() {
        std::fs::write(
            folder.join(format!("{}.png", index + 1)),
            files_a::png(*color),
        )
        .expect("fixture image");
    }

    folder
}

/// Whether `pixel` is `color` partly faded over the stage, the same fraction per channel.
fn is_blend(pixel: [u8; 3], color: [u8; 3]) -> bool {
    let steps: Vec<f64> = (0..3)
        .filter(|&c| color[c].abs_diff(STAGE[c]) > 40)
        .map(|c| {
            (f64::from(pixel[c]) - f64::from(STAGE[c]))
                / (f64::from(color[c]) - f64::from(STAGE[c]))
        })
        .collect();
    let (low, high) = steps
        .iter()
        .fold((f64::MAX, f64::MIN), |(l, h), &s| (l.min(s), h.max(s)));

    !steps.is_empty() && steps.iter().all(|&s| 0.05 < s && s < 0.95) && high - low < 0.1
}

/// Start and end (exclusive) of the first and last runs of at least 60 stage pixels.
fn stage(frame: &stilra_journey::Frame, y: i32) -> Option<(i32, i32)> {
    let width = frame.width as i32;
    let mut runs = Vec::new();
    let (mut start, mut length) = (0, 0);

    for (x, _, pixel) in frame.pixels([0, y, width, 1]) {
        if pixel == STAGE {
            if length == 0 {
                start = x;
            }

            length += 1;
        } else {
            if length >= 60 {
                runs.push((start, start + length));
            }

            length = 0;
        }
    }

    if length >= 60 {
        runs.push((start, start + length));
    }

    Some((runs.first()?.0, runs.last()?.1))
}

struct Viewer {
    app: usize,
    mid: i32,
    center: i32,
    left: i32,
    right: i32,
    next: (i32, i32),
    previous: (i32, i32),
    counter: Rect,
}

fn mid_slide(
    frame: &Frame,
    viewer: &Viewer,
    outgoing: [u8; 3],
    incoming: [u8; 3],
    rightward: bool,
) -> bool {
    let at = |x| files_a::pixel(frame, x, viewer.mid);
    let outside = [at(viewer.left - 4), at(viewer.right + 4)];

    if outside.iter().any(|&p| p == outgoing || p == incoming) {
        return false;
    }

    // Span centres, not left edges: offset in the slide direction for most of the
    // eased slide, not only its first frames (apps read real time plus skips, so under
    // load the first frames can pass between two samples).
    let sign = if rightward { 1 } else { -1 };
    let found = |color| files_a::span(frame, viewer.mid, color).map(|(a, b)| (a + b) / 2);
    let incoming_x = found(incoming);
    let outgoing_x = found(outgoing);

    incoming_x.is_some_and(|x| (x - viewer.center) * sign > 30)
        || outgoing_x.is_some_and(|x| (x - viewer.center) * sign < -30)
}

fn shows(journey: &mut Journey, viewer: &Viewer, what: &str, color: [u8; 3]) -> Frame {
    files_a::until_motion(journey, viewer.app, what, |f| {
        files_a::pixel(f, f.width as i32 / 2, viewer.mid) == color
    })
}

/// Opens the first image and measures the stage; returns the viewer and the first frame.
fn open(journey: &mut Journey, extra: &str) -> (Viewer, Frame) {
    let folder = folder(journey);
    let app = files_a::launch_animated(journey, env!("CARGO_BIN_EXE_files"), &folder, extra);
    journey.key("Home");
    journey.key("Return");
    let centered = |f: &Frame| {
        let mid = f.height as i32 / 2;
        let (Some((s0, s1)), Some((i0, i1))) = (
            files_a::span(f, mid, STAGE),
            files_a::span(f, mid, COLORS[0]),
        ) else {
            return false;
        };

        ((i0 - s0) - (s1 - i1)).abs() <= 9
    };

    let first = files_a::until_motion(journey, app, "the opening image to settle", centered);
    let mid = first.height as i32 / 2;
    let (left, right) = stage(&first, mid).expect("the stage is visible");
    assert!(
        left < first.width as i32 / 2 && first.width as i32 / 2 < right,
        "stage visible"
    );
    let center = (left + right) / 2;
    // The 920 px card with 48 px stage insets.
    let scale = f64::from(right - left) / f64::from(920 - 2 * 48);
    let px = |value: f64| (value * scale).round() as i32;
    let footer = (mid..first.height as i32)
        .find(|&y| files_a::pixel(&first, left + 12, y) != STAGE)
        .expect("the footer");
    let viewer = Viewer {
        app,
        mid,
        center,
        left,
        right,
        next: (center + px(46.0), footer + px(24.0)),
        previous: (center - px(46.0), footer + px(24.0)),
        counter: [center - px(28.0), footer + px(6.0), px(56.0), px(36.0)],
    };

    (viewer, first)
}

fn slide(
    journey: &mut Journey,
    viewer: &Viewer,
    outgoing: [u8; 3],
    incoming: [u8; 3],
    rightward: bool,
    trigger: impl FnOnce(&mut Journey),
) {
    trigger(journey);
    files_a::until_motion(
        journey,
        viewer.app,
        "the images to slide in the navigation direction",
        |f| mid_slide(f, viewer, outgoing, incoming, rightward),
    );
    shows(journey, viewer, "the incoming image to settle", incoming);
}

#[test]
fn viewer_slide() {
    stilra_journey::run(&SLIDE, Options::default(), |journey: &mut Journey| {
        let (viewer, first) = open(journey, "");
        let next = |j: &mut Journey| files_a::click(j, viewer.next.0, viewer.next.1);
        let previous = |j: &mut Journey| files_a::click(j, viewer.previous.0, viewer.previous.1);

        let mut last = None;

        for color in &COLORS[1..] {
            next(journey);
            last = Some(shows(journey, &viewer, "the next image", *color));
        }

        assert!(
            !files_a::same(
                &last.expect("a frame"),
                viewer.counter,
                &first,
                viewer.counter
            ),
            "counter advanced"
        );
        next(journey);
        let wrapped = shows(
            journey,
            &viewer,
            "4 / 4 to wrap to the first image",
            COLORS[0],
        );
        files_a::until_motion(journey, viewer.app, "the counter to return to 1 / 4", |f| {
            files_a::same(f, viewer.counter, &first, viewer.counter)
        });
        let _ = wrapped;

        slide(journey, &viewer, COLORS[0], COLORS[1], true, next);
        slide(journey, &viewer, COLORS[1], COLORS[0], false, previous);

        // Reverse mid-motion and settle on the original image.
        next(journey);
        previous(journey);
        shows(
            journey,
            &viewer,
            "the original image after reversing",
            COLORS[0],
        );

        // Next wraps from the last image with a rightward slide.
        for color in &COLORS[1..] {
            next(journey);
            shows(journey, &viewer, "the next image", *color);
        }

        slide(journey, &viewer, COLORS[3], COLORS[0], true, next);

        // Closed and reopened, the opening image slides in from the right on an empty stage.
        slide(journey, &viewer, ABSENT, COLORS[0], true, |j| {
            j.key("Escape");
            j.key("Return");
        });
    });
}

/// Opens the first image with the persisted `transition`; whether it blended in.
fn transition(journey: &mut Journey, name: &str) -> bool {
    let extra = format!("image-viewer {{\n transition = {name}\n}}\n");
    let folder = folder(journey);
    let app = files_a::launch_animated(journey, env!("CARGO_BIN_EXE_files"), &folder, &extra);
    journey.until("Files to list the images", |j| {
        files_a::logged(j, app, "files-presented")
    });
    let mut seen = Vec::new();
    journey.key("Home");
    journey.key("Return");
    files_a::until_motion(
        journey,
        app,
        "the restarted viewer to open the first image",
        |f| {
            let mid = f.height as i32 / 2;
            let span = files_a::span(f, mid, COLORS[0]);
            let present = span.is_some_and(|(a, b)| b - a > 100);
            let stage = files_a::span(f, mid, STAGE);

            let moving = match (present, span, stage) {
                (true, Some((a, b)), Some((s0, s1))) => ((a - s0) - (s1 - b)).abs() > 4,
                _ => false,
            };

            let center = files_a::pixel(f, f.width as i32 / 2, mid);
            seen.push((moving, stage.is_some() && is_blend(center, COLORS[0])));

            present && !moving && center == COLORS[0]
        },
    );
    assert!(!seen.iter().any(|s| s.0), "{name} moved the image sideways");

    seen.iter().any(|s| s.1)
}

#[test]
fn viewer_fade() {
    stilra_journey::run(&FADE, Options::default(), |journey: &mut Journey| {
        assert!(
            transition(journey, "fade"),
            "fade did not blend the opening image"
        );
    });
}

#[test]
fn viewer_none() {
    stilra_journey::run(&NONE, Options::default(), |journey: &mut Journey| {
        assert!(
            !transition(journey, "none"),
            "none still blended the opening image"
        );
    });
}
