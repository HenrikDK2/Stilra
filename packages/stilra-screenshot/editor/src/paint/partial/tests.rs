//! Drives the in-place repaint beside a full redraw of every frame.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use std::collections::BTreeMap;

use stilra_config::Look;
use stilra_ui::{Shapes, Text};

use super::*;
use crate::{
    Mode, Selection, Tool, Topology,
    input::Hit,
    toolbar::{self, Action, OptionsMenu, Stage},
};
use screenshot_annotations::damage::between;

const NAME: &str = "DP-1";
const FONT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../libs/toolkit/font/tests/fixtures/NotoSans.ttf"
);

/// What a user can change between two frames.
struct Session {
    frames: BTreeMap<String, Arc<Still>>,
    topology: Topology,
    mode: Mode,
    tool: Tool,
    controls: toolbar::Controls,
    selection: Option<Selection>,
    pointer: Option<(i32, i32)>,
    focus: Option<usize>,
    feedback: stilra_ui::interact::PointerFeedback<(u32, Hit)>,
    now: u64,
    notice: Option<&'static str>,
    text: Text,
    shapes: Shapes,
    look: Look,
}

/// Both ways to reach a frame, and how often the short one was taken.
struct Pair {
    view: (Rect, Size, Scale),
    pixels: Vec<u32>,
    shown: Option<Shown>,
    saved: Vec<u32>,
    repainted: usize,
    /// Pixels the last repaint restored.
    touched: usize,
}

fn edges(damage: SurfaceDamage) -> Option<[i32; 4]> {
    match damage {
        SurfaceDamage::Full => None,
        SurfaceDamage::None => Some([0; 4]),
        SurfaceDamage::Buffer {
            x,
            y,
            width,
            height,
        } => Some([x, y, width, height]),
    }
}

fn capture(size: Size, seed: u32) -> Arc<Still> {
    let pixels = (0..size.area() as u32)
        .map(|index| 0xff00_0000 | index.wrapping_add(seed).wrapping_mul(2_654_435_761) >> 8)
        .collect();

    Arc::new(Still { size, pixels })
}

impl Session {
    fn new(size: Size) -> Self {
        let window = ["--window", NAME, "a", "120", "90", "400", "260", "0", "0"];

        Self {
            frames: BTreeMap::from([(NAME.to_owned(), capture(size, 0))]),
            topology: Topology::parse(window.map(str::to_owned)).unwrap(),
            mode: Mode::Region,
            tool: Tool::Select,
            controls: toolbar::Controls::default(),
            selection: None,
            pointer: None,
            focus: None,
            feedback: Default::default(),
            now: 0,
            notice: None,
            // A fallback face arriving between two paints would change a label.
            text: Text::new(FONT, FONT).without_fallback_discovery(),
            shapes: Shapes::default(),
            look: Look::default(),
        }
    }

    /// Paints the frame both ways and compares pixels and damage.
    fn check(&mut self, pair: &mut Pair, step: &str) {
        let (bounds, size, scale) = pair.view;
        let model = Model {
            frames: &self.frames,
            topology: &self.topology,
            mode: self.mode,
            tool: self.tool,
            color: toolbar::COLORS[0],
            width: 3,
            selection: self.selection.as_ref(),
            pointer: self.pointer.map(|point| (1, point)),
            feedback: &self.feedback,
            now: self.now,
            target: self.pointer.map(|point| (1, point)),
            controls: self.controls,
            mode_widths: [90, 96, 92],
            folder: "Pictures",
            focus: self.focus,
            focused_output: Some(1),
            context: None,
            typing: None,
            typing_focused: false,
            notice: self.notice,
        };
        let mut full = vec![0; size.area()];
        model.draw(
            1,
            NAME,
            bounds,
            &mut full,
            &mut Vec::new(),
            &mut Vec::new(),
            size,
            scale,
            &mut self.shapes,
            &mut self.text,
            &self.look,
        );
        let expected = between(&pair.pixels, &full, size);

        let next = model.shown(1, NAME, bounds, size, scale);
        if let (Some(last), Some(next)) = (&pair.shown, &next) {
            let before = pair.pixels.clone();
            let resources = (&mut self.shapes, &mut self.text, &self.look);
            let found = repaint((last, next), &mut pair.pixels, &mut pair.saved, |pixels| {
                model.draw_overlays((1, NAME), (bounds, scale), pixels, resources)
            });

            if found.is_some() {
                pair.repainted += 1;
                pair.touched = pair.saved.len();
                if pair.pixels != full {
                    let wrong = pair.pixels.iter().zip(&full).position(|(a, b)| a != b);
                    panic!("{step}: first wrong pixel {wrong:?}");
                }
                assert_eq!(found.map(edges), Some(edges(expected)), "{step}: damage");
            } else {
                assert!(before == pair.pixels, "{step}: a refusal changes nothing");
            }
        }

        pair.pixels = full;
        pair.shown = next;
    }
}

fn session(size: Size, scale: Scale, script: impl Fn(&mut Session, &mut Pair)) -> Pair {
    // The largest logical size whose pixels fit the buffer, as the compositor configures it.
    let logical = |pixels: u32| {
        let fits = |&length: &i32| scale.physical(length) <= pixels as i32;
        (1..=pixels as i32).rev().find(fits).unwrap()
    };
    let bounds = Rect::new(0, 0, logical(size.width), logical(size.height));
    let mut pair = Pair {
        view: (bounds, size, scale),
        pixels: Vec::new(),
        shown: None,
        saved: Vec::new(),
        repainted: 0,
        touched: 0,
    };
    let mut session = Session::new(size);
    session.check(&mut pair, "open");
    script(&mut session, &mut pair);

    pair
}

fn drag(session: &mut Session, pair: &mut Pair) {
    let bounds = pair.view.0;
    let mut selection = Selection::new(1, bounds);
    selection.crop.press(200, 150);
    session.selection = Some(selection);

    // Outward, back over the start, onto the toolbar and off the screen's edges.
    for point in [
        (201, 151),
        (260, 190),
        (420, 300),
        (4, 3),
        (bounds.width / 2, bounds.height - 40),
        (bounds.width - 1, bounds.height - 1),
        (330, 260),
    ] {
        session.pointer = Some(point);
        let selection = session.selection.as_mut().unwrap();
        selection.crop.motion(point.0, point.1);
        session.check(pair, &format!("drag to {point:?}"));
    }

    let selection = session.selection.as_mut().unwrap();
    selection.crop.release();
    selection.confirmed = true;
    session.controls.stage = Stage::Annotation;
    session.check(pair, "release");
}

fn hover(session: &mut Session, pair: &mut Pair) {
    let bounds = pair.view.0;

    for mode in [Mode::Window, Mode::Output, Mode::Region] {
        session.mode = mode;
        for point in [(10, 10), (130, 100), (521, 351)] {
            session.pointer = Some(point);
            session.check(pair, &format!("hover {point:?}"));
        }
    }

    // Along the toolbar: tints fade and tooltips open above the items.
    for x in (bounds.width / 2 - 340..bounds.width / 2 + 340).step_by(53) {
        for up in [30, 75] {
            session.pointer = Some((x, bounds.height - up));
            session.now += 40_000_000;
            let target = Some((1, Hit::Toolbar(Action::Options)));
            session
                .feedback
                .track(target.filter(|_| x % 2 == 0), session.now);
            session.check(pair, &format!("toolbar {x},{up}"));
        }
    }
    session.pointer = None;
    for item in [0, 2, 3, 5, 9, 14, 17] {
        session.focus = Some(item);
        session.check(pair, &format!("focus {item}"));
    }
}

fn equals_a_full_redraw(size: Size, units: u32) {
    let pair = session(size, Scale::from_units(units), |session, pair| {
        hover(session, pair);
        drag(session, pair);
        hover(session, pair);
    });
    assert!(pair.repainted > 40, "{} repaints", pair.repainted);
}

#[test]
fn a_repainted_frame_equals_a_full_redraw() {
    equals_a_full_redraw(Size::new(700, 400), 120);
}

#[test]
fn a_repainted_frame_equals_a_full_redraw_at_a_fractional_scale() {
    equals_a_full_redraw(Size::new(805, 460), 138);
}

#[test]
fn a_repainted_frame_equals_a_full_redraw_at_scale_1_5() {
    equals_a_full_redraw(Size::new(1050, 600), 180);
}

#[test]
fn other_pictures_and_dialogs_are_drawn_in_full() {
    let size = Size::new(1100, 700);
    session(size, Scale::ONE, |session, pair| {
        drag(session, pair);
        let refused = |session: &mut Session, pair: &mut Pair, step: &str| {
            let before = pair.repainted;
            session.check(pair, step);
            assert_eq!(pair.repainted, before, "{step}");
        };

        session.notice = Some("Saved");
        refused(session, pair, "a notice opens");
        session.notice = None;
        refused(session, pair, "the notice closes");
        session.controls.options = OptionsMenu::Settings;
        refused(session, pair, "options open");
        session.controls.options = OptionsMenu::Closed;
        refused(session, pair, "options close");
        session.frames.insert(NAME.to_owned(), capture(size, 9));
        refused(session, pair, "another capture");

        let marks = &mut session.selection.as_mut().unwrap().marks;
        marks.begin(Tool::Rectangle, (240, 180), toolbar::COLORS[0], 3);
        marks.motion((300, 240));
        refused(session, pair, "an annotation");
    });
}

/// A pointer move on a 4K output used to dim, copy and compare all 8.3 million pixels.
#[test]
fn a_drag_step_on_a_4k_output_touches_a_fraction_of_it() {
    let size = Size::new(3840, 2160);
    let pair = session(size, Scale::from_units(180), |session, pair| {
        let mut selection = Selection::new(1, pair.view.0);
        selection.crop.press(300, 200);
        session.selection = Some(selection);
        for step in 0..2 {
            let point = (1500 + 6 * step, 900 + 4 * step);
            let selection = session.selection.as_mut().unwrap();
            selection.crop.motion(point.0, point.1);
            session.pointer = Some(point);
            session.check(pair, "drag");
        }
    });

    assert_eq!(pair.repainted, 2);
    assert!(
        pair.touched < size.area() / 8,
        "{} pixels touched",
        pair.touched
    );
}
