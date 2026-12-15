//! Zoom in screen pixels: 100% is one picture pixel per buffer pixel at every output scale.
use std::{cell::Cell, path::Path};

use super::*;
use crate::{Rect, Scale, Shapes, Text, Theme, Widgets, interact::PointerHit};

const SCALES: [u32; 3] = [120, 138, 240];
/// Half the width of the blue band at the picture's horizontal centre.
const BAND: usize = 100;

struct Source(Cell<u64>);

impl ImageSource for Source {
    fn load(&mut self, _: &Path) -> u64 {
        1
    }

    fn motion(&self) -> ImageMotion {
        ImageMotion::embedded(false)
    }

    fn now(&self) -> u64 {
        self.0.get()
    }
}

fn layout() -> Layout {
    Layout::new(Rect::new(0, 0, 920, 688), false)
}

/// Red, with a blue band `2 * BAND` pixels wide down the middle.
fn open(width: usize, height: usize) -> (ImageView, Source) {
    let mut source = Source(Cell::new(0));
    let mut view = ImageView::embedded(vec!["a".into(), "b".into()], 0, &mut source);
    let pixels = (0..width * height)
        .map(|i| {
            if (width / 2 - BAND..width / 2 + BAND).contains(&(i % width)) {
                0xff0000ff
            } else {
                0xffff0000
            }
        })
        .collect();
    assert!(view.receive(
        1,
        Some(Picture {
            width,
            height,
            pixels,
            levels: Default::default(),
        }),
        0
    ));
    (view, source)
}

/// Paint at `units`/120 and return the buffer row through the stage centre.
fn row(view: &ImageView, units: u32) -> Vec<u32> {
    let scale = Scale::from_units(units);
    let area = Rect::new(0, 0, 920, 688);
    let (width, height) = (scale.physical(920) as usize, scale.physical(688) as usize);
    let mut text = Text::new("Inter", "monospace");
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut pixels = vec![0; width * height];
    Widgets::new(&mut text, &theme, &mut shapes)
        .draw(&mut pixels, area, scale, |b| view.paint(b, &layout(), 0));
    let y = scale.physical(layout().stage.center().1) as usize;
    pixels[y * width..][..width].to_vec()
}

fn count(row: &[u32], color: u32) -> usize {
    row.iter().filter(|pixel| **pixel == color).count()
}

/// Picture pixels: red, blue or a blend of the two.
fn picture(row: &[u32]) -> usize {
    row.iter()
        .filter(|pixel| {
            **pixel >> 24 == 0xff && **pixel >> 8 & 0xff == 0 && **pixel & 0xff00ff != 0
        })
        .count()
}

fn key(view: &mut ImageView, source: &mut Source, sym: u32) {
    let event = ImageInput::Key {
        sym,
        shift: false,
        ctrl: false,
    };
    view.input(&layout(), source, event);
}

fn scale(view: &ImageView) -> f64 {
    view.zoom.place(view.geometry(&layout()).unwrap(), 0).scale
}

#[test]
fn one_hundred_percent_is_one_buffer_pixel_per_picture_pixel_at_every_scale() {
    for units in SCALES {
        let (mut view, mut source) = open(3000, 600);
        row(&view, units);
        key(&mut view, &mut source, 0x31);
        assert_eq!(scale(&view), 1.0, "{units}");
        assert_eq!(count(&row(&view, units), 0xff0000ff), 2 * BAND, "{units}");
    }
}

#[test]
fn just_below_one_hundred_percent_is_never_larger_than_it() {
    for units in SCALES {
        let (mut view, mut source) = open(3000, 600);
        row(&view, units);
        let geometry = view.geometry(&layout()).unwrap();
        view.zoom.to(geometry, 0, 0.99, (0.0, 0.0));
        let below = count(&row(&view, units), 0xff0000ff);
        key(&mut view, &mut source, 0x31);
        let at = count(&row(&view, units), 0xff0000ff);
        assert!(below <= at && at - below <= 4, "{units}: {below} vs {at}");
    }
}

#[test]
fn a_picture_that_fits_the_screen_stays_one_to_one_at_fit_and_at_one_hundred_percent() {
    for units in SCALES {
        let stage = layout().stage.scaled(Scale::from_units(units)).width as usize;
        let (mut view, mut source) = open(1500, 600);
        let fitted = picture(&row(&view, units));
        assert_eq!(fitted, 1500.min(stage), "{units}: fit never enlarges");
        key(&mut view, &mut source, 0x31);
        let actual = picture(&row(&view, units));
        assert_eq!(actual, fitted, "{units}: 100% is not smaller than fit");
    }
}

#[test]
fn the_hand_shows_only_when_the_zoomed_picture_overflows() {
    for units in SCALES {
        let (mut view, mut source) = open(400, 300);
        row(&view, units);
        let (x, y) = layout().stage.center();
        let (x, y) = (f64::from(x), f64::from(y));
        source.0.set(0);
        view.input(&layout(), &mut source, ImageInput::Press(x, y));
        source.0.set(1);
        view.input(&layout(), &mut source, ImageInput::Press(x, y));
        assert_eq!(scale(&view), 2.0, "{units}");
        let overflows = 800 > layout().stage.scaled(Scale::from_units(units)).width;
        let hit = view.pointer_hit(&layout(), x, y);
        assert_eq!(hit == PointerHit::Drag, overflows, "{units}");

        key(&mut view, &mut source, 0x30);
        let (mut view, mut source) = open(3000, 600);
        row(&view, units);
        key(&mut view, &mut source, 0x31);
        assert!(
            view.pointer_hit(&layout(), x, y) == PointerHit::Drag,
            "{units}"
        );
    }
}

#[test]
fn dragging_follows_the_pointer_on_screen_at_every_scale() {
    for units in SCALES {
        let factor = f64::from(units) / 120.0;
        let (mut view, mut source) = open(3000, 600);
        row(&view, units);
        key(&mut view, &mut source, 0x31);
        let before = view.zoom.place(view.geometry(&layout()).unwrap(), 0);
        view.input(&layout(), &mut source, ImageInput::Press(400.0, 300.0));
        view.input(&layout(), &mut source, ImageInput::Move(350.0, 300.0));
        let after = view.zoom.place(view.geometry(&layout()).unwrap(), 0);
        assert!(
            (after.cx - before.cx - 50.0 * factor).abs() < 1e-9,
            "{units}: {before:?} {after:?}"
        );
    }
}

#[test]
fn a_wheel_notch_pans_the_same_distance_on_screen_at_every_scale() {
    for units in SCALES {
        let factor = f64::from(units) / 120.0;
        let (mut view, mut source) = open(3000, 3000);
        row(&view, units);
        key(&mut view, &mut source, 0x31);
        let geometry = view.geometry(&layout()).unwrap();
        let before = view.zoom.place(geometry, 0).cy;
        let y = crate::scroll::AxisFrame {
            pixels: 15.0,
            notches: 1.0,
            wheel: true,
            ..Default::default()
        };
        let scroll = ImageInput::Scroll {
            axes: (Default::default(), y),
            ctrl: false,
        };
        view.input(&layout(), &mut source, scroll);
        let moved = view.zoom.place(geometry, 0).cy - before;
        // Scroll positions land on whole logical pixels.
        assert!((moved - 72.0 * factor).abs() <= factor, "{units}: {moved}");
    }
}
