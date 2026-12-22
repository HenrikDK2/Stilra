//! The embedded Files preview switches in place regardless of standalone viewer settings.

use stilra_journey::{Control, Frame, Input, Journey, Meta, Options, Rect, files_a, files_b};

macro_rules! meta {
    ($const:ident, $name:literal, $risk:literal) => {
        const $const: Meta = Meta {
            name: $name,
            risk: $risk,
            doc: "docs/usage/files.md#selection-and-views",
            paths: &["packages/stilra-files/main/src/app", "libs/toolkit/ui"],
            replaces: "python journey files_viewer_motion.py (cases files-viewer, files-restart)",
            ..Meta::DEFAULT
        };
    };
}

meta!(
    SLIDE,
    "viewer_slide",
    "the viewer shows the wrong image or counter on Next/Previous, moves away from the \
     center of the stage, or Next does not wrap"
);
meta!(
    FADE,
    "viewer_fade",
    "a standalone fade preference causes Files to blend images during navigation"
);
meta!(
    NONE,
    "viewer_none",
    "a standalone none preference disrupts rapid Files preview navigation"
);
meta!(
    ZOOM,
    "viewer_zoom",
    "the Files preview ignores the zoom keys or Ctrl+wheel, enlarges a small picture to fit, \
     or leaves the picture off the stage center while zooming"
);
meta!(
    POINTER,
    "viewer_pointer",
    "moving the pointer over a preview redraws the whole Files window every time, or a \
     preview button stops lighting up under it"
);
stilra_journey::catalog!(SLIDE, FADE, NONE, ZOOM, POINTER);

const COLORS: [[u8; 3]; 4] = [
    [235, 21, 161],
    [17, 211, 87],
    [231, 103, 27],
    [86, 116, 138],
];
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

struct Viewer {
    app: usize,
    center: i32,
    mid: i32,
    next: (i32, i32),
    previous: (i32, i32),
    counter: Rect,
    name: Rect,
}

impl Viewer {
    /// Every sampled frame during a switch must retain one complete native-size picture.
    fn shows(&self, journey: &mut Journey, old: Option<usize>, target: usize) -> Frame {
        files_a::until_motion(journey, self.app, "the centered image", |frame| {
            let color = files_a::pixel(frame, self.center, self.mid);
            if color != COLORS[target] {
                let Some(index) = old else {
                    return false;
                };
                assert_eq!(color, COLORS[index], "preview blanked or blended");
            }
            let (left, right) = files_a::span(frame, self.mid, color).expect("image");
            assert_eq!(right - left, files_b::SIDE as i32);
            assert!((left + right - 2 * self.center).abs() <= 2, "image slid");
            color == COLORS[target]
        })
    }

    fn caption_matches(&self, before: &Frame, after: &Frame, expected: bool) {
        for area in [self.name, self.counter] {
            assert_eq!(files_a::same(before, area, after, area), expected);
        }
    }
}

fn open(journey: &mut Journey, transition: &str) -> (Viewer, Frame) {
    let extra = format!("image-viewer {{\n transition = {transition}\n}}\n");
    let folder = folder(journey);
    let app = files_a::FilesFixture::themed(env!("CARGO_BIN_EXE_stilra-files"))
        .settings(&extra)
        .animated()
        .with_viewer()
        .launch(journey, &folder)
        .app;
    files_a::listed(journey, app, &folder, COLORS.len());
    let [x, y, width, height] = journey.content("files");
    // 12px surround, 52px toolbar, 12px lower inset.
    let viewer = Viewer {
        app,
        center: x + width / 2,
        mid: y + height / 2 + 20,
        next: (x + width - 94, y + 38),
        previous: (x + width - 206, y + 38),
        counter: [x + width - 188, y + 20, 76, 36],
        name: [x + 28, y + 20, 80, 36],
    };
    journey.key("Home");
    journey.key("Return");
    let first = viewer.shows(journey, None, 0);
    (viewer, first)
}

#[test]
fn viewer_slide() {
    stilra_journey::run(&SLIDE, Options::default(), |journey: &mut Journey| {
        let (viewer, first) = open(journey, "slide");
        let next = |j: &mut Journey| files_a::click(j, viewer.next.0, viewer.next.1);

        for index in 1..COLORS.len() {
            next(journey);
            let image = viewer.shows(journey, Some(index - 1), index);
            viewer.caption_matches(&first, &image, false);
        }

        next(journey);
        let wrapped = viewer.shows(journey, Some(3), 0);
        viewer.caption_matches(&first, &wrapped, true);
        next(journey);
        viewer.shows(journey, Some(0), 1);
        files_a::click(journey, viewer.previous.0, viewer.previous.1);
        let previous = viewer.shows(journey, Some(1), 0);
        viewer.caption_matches(&first, &previous, true);
        journey.key("Escape");
        journey.until("Files to close the preview", |j| {
            files_a::logged(j, viewer.app, "files-viewer-closed")
        });
        journey.key("Return");
        let reopened = viewer.shows(journey, None, 0);
        viewer.caption_matches(&first, &reopened, true);
    });
}

#[test]
fn viewer_fade() {
    stilra_journey::run(&FADE, Options::default(), |journey: &mut Journey| {
        let (viewer, first) = open(journey, "fade");
        journey.key("Right");
        let second = viewer.shows(journey, Some(0), 1);
        viewer.caption_matches(&first, &second, false);
        journey.key("Left");
        let back = viewer.shows(journey, Some(1), 0);
        viewer.caption_matches(&first, &back, true);
    });
}

#[test]
fn viewer_none() {
    stilra_journey::run(&NONE, Options::default(), |journey: &mut Journey| {
        let (viewer, first) = open(journey, "none");
        journey.key("Right");
        journey.key("Right");
        viewer.shows(journey, None, 2);
        journey.key("Left");
        journey.key("Left");
        let back = viewer.shows(journey, None, 0);
        viewer.caption_matches(&first, &back, true);
    });
}

const LEFT_CTRL: u32 = 29;

#[test]
fn viewer_zoom() {
    stilra_journey::run(&ZOOM, Options::default(), |journey: &mut Journey| {
        let (viewer, _) = open(journey, "slide");
        let side = files_b::SIDE as i32;
        let zoomed = |journey: &mut Journey, what: &str, width: i32| {
            files_a::until_motion(journey, viewer.app, what, |frame| {
                let color = COLORS[0];
                files_a::span(frame, viewer.mid, color).is_some_and(|(left, right)| {
                    (right - left - width).abs() <= 2
                        && (left + right - 2 * viewer.center).abs() <= 2
                })
            });
        };

        journey.key("1");
        zoomed(
            journey,
            "100% of a small picture to stay at its own size",
            side,
        );
        journey.key("=");
        zoomed(journey, "a zoom key to enlarge by a step", side * 5 / 4);
        journey.key("0");
        zoomed(journey, "fit to return", side);

        journey.pointer_to(viewer.center, viewer.mid);
        journey.send_key(LEFT_CTRL, true);
        journey.input(Input::Wheel { notches: 1 });
        journey.send_key(LEFT_CTRL, false);
        zoomed(journey, "Ctrl+wheel to enlarge by a step", side * 5 / 4);
        journey.key("Escape");
        journey.until("Files to close the preview", |j| {
            files_a::logged(j, viewer.app, "files-viewer-closed")
        });
    });
}

#[test]
fn viewer_pointer() {
    stilra_journey::run(&POINTER, Options::default(), |journey: &mut Journey| {
        let (viewer, _) = open(journey, "none");
        journey.pointer_to(viewer.center, viewer.mid);
        // The grid behind the preview is still easing its caption open.
        journey.frames(120);
        let before = journey.frame();
        let paints = files_a::scrolls(&journey.app(viewer.app).log()).len();

        for step in 1..=10 {
            journey.pointer_to(viewer.center + 8 * step, viewer.mid - 4 * step);
            journey.frames(1);
        }
        journey.settle();
        assert_eq!(
            files_a::scrolls(&journey.app(viewer.app).log()).len(),
            paints,
            "a pointer move that changes nothing redrew Files"
        );

        let (x, y) = viewer.next;
        let button = [x - 14, y - 14, 28, 28];
        journey.pointer_to(x, y);
        journey.until_frame("the button to light up", |frame| {
            !files_a::same(frame, button, &before, button)
        });
        journey.pointer_to(viewer.center, viewer.mid);
        journey.until_frame("the button to dim", |frame| {
            files_a::same(frame, button, &before, button)
        });
    });
}
