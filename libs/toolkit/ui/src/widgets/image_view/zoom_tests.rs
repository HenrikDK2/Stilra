use std::cell::Cell;

use super::*;
use crate::{Rect, Scale, Shapes, Text, Theme, Widgets, interact::PointerHit};

const SIDE: usize = 1000;

struct Source {
    now: Cell<u64>,
    glide: bool,
}

impl ImageSource for Source {
    fn load(&mut self, _: &Path) -> u64 {
        1
    }

    fn motion(&self) -> ImageMotion {
        ImageMotion::embedded(self.glide)
    }

    fn now(&self) -> u64 {
        self.now.get()
    }
}

fn layout() -> Layout {
    Layout::new(Rect::new(0, 0, 920, 688), false)
}

/// A 2000 × 1000 picture, red on the left and blue on the right, in a two-image view.
fn open(glide: bool) -> (ImageView, Source) {
    let mut source = Source {
        now: Cell::new(0),
        glide,
    };
    let mut view = ImageView::embedded(vec!["a".into(), "b".into()], 0, &mut source);
    let pixels = (0..2 * SIDE * SIDE)
        .map(|i| {
            if i % (2 * SIDE) < SIDE {
                0xffff0000
            } else {
                0xff0000ff
            }
        })
        .collect();
    let picture = Picture {
        width: 2 * SIDE,
        height: SIDE,
        pixels,
        levels: Default::default(),
    };
    assert!(view.receive(1, Some(picture), 0));

    (view, source)
}

fn key(view: &mut ImageView, source: &mut Source, sym: u32, ctrl: bool) {
    view.input(
        &layout(),
        source,
        ImageInput::Key {
            sym,
            shift: false,
            ctrl,
        },
    );
}

fn scale(view: &ImageView, now: u64) -> f64 {
    let geometry = view.geometry(&layout()).unwrap();
    view.zoom.place(geometry, now).scale
}

fn wheel(notches: f64, ctrl: bool) -> ImageInput {
    let y = AxisFrame {
        pixels: notches * 15.0,
        notches,
        stop: false,
        wheel: true,
        time: 0,
    };
    ImageInput::Scroll {
        axes: (AxisFrame::default(), y),
        ctrl,
    }
}

fn fit() -> f64 {
    872.0 / 2000.0
}

#[test]
fn plus_minus_zero_and_one_zoom_with_or_without_ctrl() {
    let (mut view, mut source) = open(false);
    assert!(!view.zoom.zoomed());
    assert!((scale(&view, 0) - fit()).abs() < 1e-9);

    for (sym, ctrl) in [(0x2b, false), (0x3d, true)] {
        key(&mut view, &mut source, sym, ctrl);
    }
    assert!(view.zoom.zoomed());
    assert!((scale(&view, 0) - fit() * 1.5625).abs() < 1e-9);
    key(&mut view, &mut source, 0x2d, true);
    assert!((scale(&view, 0) - fit() * 1.25).abs() < 1e-9);
    key(&mut view, &mut source, 0x31, false);
    assert_eq!(scale(&view, 0), 1.0);
    key(&mut view, &mut source, 0x30, true);
    assert!(!view.zoom.zoomed() && (scale(&view, 0) - fit()).abs() < 1e-9);

    for _ in 0..40 {
        key(&mut view, &mut source, 0x2b, false);
    }
    assert_eq!(scale(&view, 0), 8.0);
}

#[test]
fn arrows_still_navigate_while_zoomed() {
    let (mut view, mut source) = open(false);
    key(&mut view, &mut source, 0x31, false);
    key(&mut view, &mut source, 0xff53, false);
    assert_eq!(view.selected, 1);
}

#[test]
fn ctrl_wheel_zooms_about_the_pointer() {
    let (mut view, mut source) = open(false);
    let layout = layout();
    let (x, y) = (500.0, 400.0);
    view.input(&layout, &mut source, ImageInput::Move(x, y));
    let geometry = view.geometry(&layout).unwrap();
    let under = |view: &ImageView| {
        let place = view.zoom.place(geometry, 0);
        let stage = layout.stage;
        (
            place.cx + (x - f64::from(stage.x) - f64::from(stage.width) / 2.0) / place.scale,
            place.cy + (y - f64::from(stage.y) - f64::from(stage.height) / 2.0) / place.scale,
        )
    };
    let before = under(&view);
    view.input(&layout, &mut source, wheel(-3.0, true));

    assert!(view.zoom.zoomed() && scale(&view, 0) > fit() * 1.9);
    let after = under(&view);
    assert!((before.0 - after.0).abs() < 1e-6 && (before.1 - after.1).abs() < 1e-6);
    view.input(&layout, &mut source, wheel(3.0, true));
    assert!(!view.zoom.zoomed());
    assert_eq!(view.selected, 0);
}

#[test]
fn double_click_toggles_fit_and_actual_size() {
    let (mut view, mut source) = open(false);
    let layout = layout();
    let click = |view: &mut ImageView, source: &mut Source, at: u64| {
        source.now.set(at);
        view.input(&layout, source, ImageInput::Press(300.0, 300.0));
        view.input(&layout, source, ImageInput::Release(300.0, 300.0));
    };
    click(&mut view, &mut source, 0);
    assert!(!view.zoom.zoomed());
    click(&mut view, &mut source, 100_000_000);
    assert!(view.zoom.zoomed());
    assert_eq!(scale(&view, 0), 1.0);
    click(&mut view, &mut source, 900_000_000);
    assert!(view.zoom.zoomed(), "a slow second click is a new click");
    click(&mut view, &mut source, 1_000_000_000);
    assert!(!view.zoom.zoomed());
}

#[test]
fn dragging_pans_a_zoomed_picture_and_shows_the_hand() {
    let (mut view, mut source) = open(false);
    let layout = layout();
    assert!(view.pointer_hit(&layout, 400.0, 300.0) == PointerHit::None);
    key(&mut view, &mut source, 0x31, false);
    assert!(view.pointer_hit(&layout, 400.0, 300.0) == PointerHit::Drag);
    assert!(view.pointer_hit(&layout, 4.0, 300.0) == PointerHit::None);
    let geometry = view.geometry(&layout).unwrap();
    let before = view.zoom.place(geometry, 0);

    view.input(&layout, &mut source, ImageInput::Press(400.0, 300.0));
    assert!(view.pointer_hit(&layout, 400.0, 300.0) == PointerHit::Grabbing);
    view.input(&layout, &mut source, ImageInput::Move(350.0, 330.0));
    let after = view.zoom.place(geometry, 0);
    assert_eq!((after.cx - before.cx, after.cy - before.cy), (50.0, -30.0));
    view.input(&layout, &mut source, ImageInput::Release(350.0, 330.0));
    assert!(view.pointer_hit(&layout, 400.0, 300.0) == PointerHit::Drag);
    view.input(&layout, &mut source, ImageInput::Move(100.0, 100.0));
    assert_eq!(view.zoom.place(geometry, 0), after);

    for _ in 0..40 {
        view.input(&layout, &mut source, ImageInput::Press(400.0, 300.0));
        view.input(&layout, &mut source, ImageInput::Move(900.0, 300.0));
        view.input(&layout, &mut source, ImageInput::Release(900.0, 300.0));
    }
    let edge = view.zoom.place(geometry, 0);
    assert_eq!(edge.cx, 436.0, "panning stops at the picture edge");
}

#[test]
fn the_wheel_pans_when_zoomed_and_navigates_at_fit() {
    let (mut view, mut source) = open(false);
    let layout = layout();
    let geometry = view.geometry(&layout).unwrap();
    key(&mut view, &mut source, 0x31, false);
    let before = view.zoom.place(geometry, 0);
    view.input(&layout, &mut source, wheel(1.0, false));
    let after = view.zoom.place(geometry, 0);

    assert_eq!(view.selected, 0);
    assert_eq!(after.cy - before.cy, 72.0);
    key(&mut view, &mut source, 0x30, false);
    view.input(&layout, &mut source, wheel(1.0, false));
    assert_eq!(view.selected, 1);
}

#[test]
fn a_wheel_glide_pans_until_it_settles() {
    let (mut view, mut source) = open(true);
    let layout = layout();
    let geometry = view.geometry(&layout).unwrap();
    key(&mut view, &mut source, 0x31, false);
    view.advance(200_000_000);
    assert!(!view.animating());
    source.now.set(200_000_000);
    view.input(&layout, &mut source, wheel(1.0, false));
    assert!(view.animating());
    let start = view.zoom.place(geometry, 0).cy;
    view.advance(210_000_000);
    assert!(view.zoom.place(geometry, 0).cy > start);
    view.advance(900_000_000);
    assert!(!view.animating());
    assert_eq!(view.zoom.place(geometry, 0).cy - start, 72.0);
}

#[test]
fn pinch_scales_from_the_gesture_start() {
    let (mut view, mut source) = open(false);
    let layout = layout();
    view.input(&layout, &mut source, ImageInput::Move(460.0, 360.0));
    view.input(&layout, &mut source, ImageInput::PinchBegin(460.0, 360.0));
    view.input(&layout, &mut source, ImageInput::Pinch(2.0));
    assert!((scale(&view, 0) - fit() * 2.0).abs() < 1e-9);
    view.input(&layout, &mut source, ImageInput::Pinch(4.0));
    assert!((scale(&view, 0) - fit() * 4.0).abs() < 1e-9);
    view.input(&layout, &mut source, ImageInput::Pinch(0.5));
    assert!(!view.zoom.zoomed());
    view.input(&layout, &mut source, ImageInput::PinchEnd);
    view.input(&layout, &mut source, ImageInput::Pinch(3.0));
    assert!(!view.zoom.zoomed(), "a pinch needs its start");
}

#[test]
fn a_cancelled_pinch_restores_the_zoom_it_started_from() {
    let (mut view, mut source) = open(false);
    let layout = layout();
    key(&mut view, &mut source, 0x31, false);
    let before = view.zoom.place(view.geometry(&layout).unwrap(), 0);
    view.input(&layout, &mut source, ImageInput::PinchBegin(460.0, 360.0));
    view.input(&layout, &mut source, ImageInput::Pinch(3.0));
    assert!(scale(&view, 0) > 2.0);
    view.input(&layout, &mut source, ImageInput::PinchCancel);
    assert_eq!(view.zoom.place(view.geometry(&layout).unwrap(), 0), before);

    key(&mut view, &mut source, 0x30, false);
    view.input(&layout, &mut source, ImageInput::PinchBegin(460.0, 360.0));
    view.input(&layout, &mut source, ImageInput::Pinch(3.0));
    view.input(&layout, &mut source, ImageInput::PinchCancel);
    assert!(!view.zoom.zoomed(), "a pinch from fit returns to fit");
}

#[test]
fn the_indicator_toggles_and_a_new_picture_starts_at_fit() {
    let (mut view, mut source) = open(false);
    let layout = layout();
    let (x, y) = view.controls(&layout)[0].1.center();
    assert!(view.pointer_hit(&layout, x.into(), y.into()) == PointerHit::Pointer);
    view.input(&layout, &mut source, ImageInput::Press(x.into(), y.into()));
    assert!(view.zoom.zoomed());
    view.input(&layout, &mut source, ImageInput::Press(x.into(), y.into()));
    assert!(!view.zoom.zoomed());
    key(&mut view, &mut source, 0x31, false);
    key(&mut view, &mut source, 0xff53, false);
    assert!(view.receive(
        1,
        Some(Picture {
            width: 4,
            height: 4,
            pixels: vec![0; 16],
            levels: Default::default(),
        }),
        1
    ));
    assert!(!view.zoom.zoomed());
}

#[test]
fn zoom_glides_briefly_and_is_instant_under_reduced_motion() {
    let (mut view, mut source) = open(true);
    key(&mut view, &mut source, 0x31, false);
    assert!(view.animating());
    let middle = scale(&view, 70_000_000);
    assert!(middle > fit() && middle < 1.0);
    view.advance(140_000_000);
    assert!(!view.animating());
    assert_eq!(scale(&view, 140_000_000), 1.0);

    let (mut view, mut source) = open(false);
    key(&mut view, &mut source, 0x31, false);
    assert!(!view.animating());
}

#[test]
fn a_zoomed_picture_is_drawn_from_its_native_pixels() {
    let (mut view, mut source) = open(false);
    let layout = layout();
    key(&mut view, &mut source, 0x31, false);
    let area = Rect::new(0, 0, 920, 688);
    let mut text = Text::hermetic();
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut pixels = vec![0; 920 * 688];
    Widgets::new(&mut text, &theme, &mut shapes).draw(&mut pixels, area, Scale::default(), |b| {
        view.paint(b, &layout, 0)
    });
    let at = |x: usize, y: usize| pixels[y * 920 + x];

    // 100% centres the red/blue seam in the stage.
    assert_eq!(at(layout.stage.x as usize + 20, 300), 0xffff0000);
    assert_eq!(at(layout.stage.right() as usize - 20, 300), 0xff0000ff);
}

#[test]
fn ctrl_wheel_during_loading_does_not_change_picture() {
    let mut source = Source {
        now: Cell::new(0),
        glide: false,
    };
    let mut view = ImageView::embedded(vec!["a".into(), "b".into()], 0, &mut source);
    view.input(&layout(), &mut source, wheel(1.0, true));
    assert_eq!(view.selected, 0);
    view.input(&layout(), &mut source, wheel(1.0, false));
    assert_eq!(view.selected, 1);
}
