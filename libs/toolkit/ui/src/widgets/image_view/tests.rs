use super::*;
use crate::{Rect, Scale, Shapes, Text, Theme, Widgets};

fn scroll_input(vertical: f64, notches: f64, stop: bool) -> ImageInput {
    let y = AxisFrame {
        pixels: vertical,
        notches,
        stop,
        wheel: notches != 0.0,
        time: 0,
    };
    ImageInput::Scroll {
        axes: (AxisFrame::default(), y),
        ctrl: false,
    }
}

struct Source(TransitionStyle);

impl ImageSource for Source {
    fn load(&mut self, _: &Path) -> u64 {
        1
    }

    fn motion(&self) -> ImageMotion {
        ImageMotion::new(self.0, 220_000_000)
    }

    fn now(&self) -> u64 {
        0
    }
}

#[test]
fn only_an_outside_click_dismisses_an_embedded_view() {
    let mut source = Source(TransitionStyle::Slide);
    let mut view = ImageView::embedded(vec![], 0, &mut source);
    let bounds = Rect::new(0, 0, 800, 600);
    let layout = Layout::new(bounds, false);
    let edge = f64::from(layout.card.x);
    let mut input = |event| view.input(&layout, &mut source, event);

    for cancel in [
        ImageInput::Leave,
        ImageInput::Move(edge - 8.0, 80.0),
        ImageInput::Move(edge + 1.0, 80.0),
    ] {
        assert!(input(ImageInput::Press(edge - 1.0, 80.0)).is_none());
        assert!(input(cancel).is_none());
        assert!(input(ImageInput::Release(edge - 1.0, 80.0)).is_none());
    }
    assert!(input(ImageInput::Press(edge + 2.0, 80.0)).is_none());
    assert!(input(ImageInput::Release(edge - 1.0, 80.0)).is_none());
    assert!(input(ImageInput::Press(4.0, 80.0)).is_none());
    assert!(input(ImageInput::Release(5.0, 80.0)) == Some(Control::Close));

    let full = Layout::new(bounds, true);

    for event in [
        ImageInput::Press(20.0, 80.0),
        ImageInput::Release(20.0, 80.0),
    ] {
        assert!(view.input(&full, &mut source, event).is_none());
    }
}

#[test]
fn closing_rejects_late_frames_and_respects_disabled_motion() {
    for style in [
        TransitionStyle::Slide,
        TransitionStyle::Fade,
        TransitionStyle::None,
    ] {
        let mut view = ImageView::new(vec!["first".into()], 0, &mut Source(style));
        view.begin_close(100);
        assert!(!view.receive(1, None, 101));
        assert_eq!(view.closed(100), style == TransitionStyle::None);
        assert!(view.closed(140_000_100));
    }
}

#[test]
fn slide_preserves_both_aspect_ratios_and_damage_clip() {
    let mut view = ImageView::new(vec![], 0, &mut Source(TransitionStyle::Slide));
    let frame = |width, height, color| Picture {
        width,
        height,
        pixels: vec![color; width * height],
        levels: Default::default(),
    };

    let red = 0xffff0000;
    let green = 0xff00ff00;
    view.decoded(0, Some(frame(1088, 544, red)), 0);
    view.advance(220_000_000);
    view.decoded(1, Some(frame(544, 1088, green)), 220_000_000);

    let area = Rect::new(0, 0, 296, 296);
    let layout = Layout::new(area, true);
    let mut pixels = vec![0; 296 * 296];
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut text = Text::new("Inter", "monospace");
    Widgets::new(&mut text, &theme, &mut shapes).draw(
        &mut pixels,
        area,
        Scale::default(),
        |brush| {
            brush.painter.set_clip(Rect::new(60, 48, 188, 200));
            view.paint(brush, &layout, 265_000_000);
        },
    );

    // The 272 × 232 stage fits the wide frame to width and the tall one to height.
    let height = |x: usize, color| {
        pixels
            .as_chunks::<296>()
            .0
            .iter()
            .filter(|row| row[x] == color)
            .count()
    };

    assert_eq!(height(52, red), 0);
    assert_eq!(height(80, red), 136);
    assert_eq!(height(240, green), 196);
}

#[test]
fn fractional_wheel_frames_do_not_skip_images_or_load_too_early() {
    let mut source = Source(TransitionStyle::None);
    let paths = ["a.png", "b.png", "c.png", "d.png"].map(PathBuf::from);
    let mut view = ImageView::new(paths.into(), 0, &mut source);
    let layout = Layout::new(Rect::new(0, 0, 800, 600), true);
    let mut scroll = |value120: i32| {
        let input = scroll_input(
            f64::from(value120) / 8.0,
            f64::from(value120) / 120.0,
            false,
        );
        view.input(&layout, &mut source, input);
        view.selected
    };

    for _ in 0..3 {
        assert_eq!(scroll(30), 0);
    }
    assert_eq!(scroll(30), 1);
    assert_eq!(scroll(300), 3);
    assert_eq!(scroll(60), 0);
    assert_eq!(scroll(360), 3);
    assert_eq!(scroll(-240), 1);
    assert_eq!(scroll(-240), 0);
}

#[test]
fn wheel_detents_and_touchpad_gestures_keep_separate_thresholds() {
    let mut source = Source(TransitionStyle::None);
    let paths = ["a.png", "b.png", "c.png", "d.png"].map(PathBuf::from);
    let mut view = ImageView::new(paths.into(), 0, &mut source);
    let layout = Layout::new(Rect::new(0, 0, 800, 600), false);
    let mut scroll = |vertical, notches, stop| {
        view.input(&layout, &mut source, scroll_input(vertical, notches, stop));
        view.selected
    };
    assert_eq!(scroll(15.0, 1.0, false), 1);
    assert_eq!(scroll(42.0, 0.0, false), 2);
    assert_eq!(scroll(42.0, 0.0, false), 2);
    assert_eq!(scroll(0.0, 0.0, true), 2);
    assert_eq!(scroll(42.0, 0.0, false), 3);
}

#[test]
fn preview_navigation_and_close_use_the_header_hit_areas() {
    let mut source = Source(TransitionStyle::Slide);
    let mut view = ImageView::embedded(vec!["first".into(), "second".into()], 0, &mut source);
    let bounds = Rect::new(0, 0, 640, 420);
    let layout = Layout::new(bounds, false);
    let click = |view: &mut ImageView, source: &mut Source, control| {
        let (_, area) = layout
            .buttons
            .iter()
            .find(|(kind, _)| *kind == control)
            .unwrap();
        let (x, y) = area.center();
        assert_eq!(y, layout.card.y + 26);
        view.input(&layout, source, ImageInput::Press(x.into(), y.into()))
    };
    assert!(click(&mut view, &mut source, Control::Next).is_none());
    assert_eq!(view.selected, 1);
    assert!(click(&mut view, &mut source, Control::Previous).is_none());
    assert_eq!(view.selected, 0);
    assert!(click(&mut view, &mut source, Control::Close) == Some(Control::Close));

    let mut single = ImageView::embedded(vec!["one".into()], 0, &mut source);
    single.input(
        &layout,
        &mut source,
        ImageInput::Key {
            sym: 0xff09,
            shift: false,
            ctrl: false,
        },
    );
    assert!(single.focus == Some(Control::Close));
}

#[test]
fn preview_keeps_native_pixels_centered_until_the_next_picture_is_ready() {
    let mut source = Source(TransitionStyle::Slide);
    let mut text = Text::new("Inter", "monospace");
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
    for units in [120, 138, 240] {
        let mut view = ImageView::embedded(vec!["one".into(), "two".into()], 0, &mut source);
        let area = Rect::new(0, 0, 640, 420);
        let layout = Layout::new(area, false);
        let scale = Scale::from_units(units);
        let screen = area.scaled(scale);
        let stage = Rect::new(24, 64, 592, 332).scaled(scale);
        let mut render = |view: &ImageView| {
            let mut px = vec![0; (screen.width * screen.height) as usize];
            widgets.draw(&mut px, area, scale, |b| view.paint(b, &layout, 0));
            px
        };
        let red = 0xffff0000;
        let small = Picture {
            width: 37,
            height: 19,
            pixels: vec![red; 37 * 19],
            levels: Default::default(),
        };
        assert!(view.receive(1, Some(small), 0));
        let first = render(&view);
        assert_eq!(first.iter().filter(|&&p| p == red).count(), 37 * 19);
        let origin = stage.place(37, 19, 0.5, 0.5);
        assert_eq!(first[(origin.y * screen.width + origin.x) as usize], red);

        view.input(
            &layout,
            &mut source,
            ImageInput::Key {
                sym: 0xff53,
                shift: false,
                ctrl: false,
            },
        );
        let pending = render(&view);
        let start = (stage.y * screen.width) as usize;
        assert_eq!(pending[start..], first[start..]);
        let green = 0xff00ff00;
        let tall = Picture {
            width: 480,
            height: 960,
            pixels: vec![green; 480 * 960],
            levels: Default::default(),
        };
        assert!(view.receive(1, Some(tall), 1));
        let last = render(&view);
        assert!(!last.contains(&red));
        let fitted = crate::image_bounds(stage, (480, 960));
        assert_eq!(fitted.height, stage.height);
        assert_eq!(
            last.iter().filter(|&&p| p == green).count(),
            (fitted.width * fitted.height) as usize
        );
    }
}

#[test]
fn viewer_hit_tracks_enabled_controls_without_delaying_press() {
    use crate::interact::PointerHit;
    let bounds = Rect::new(0, 0, 920, 688);
    for standalone in [true, false] {
        let mut source = Source(TransitionStyle::Slide);
        let layout = Layout::new(bounds, standalone);
        let make = if standalone {
            ImageView::new
        } else {
            ImageView::embedded
        };
        let mut view = make(vec!["first".into(), "next".into()], 0, &mut source);
        let single = make(vec!["first".into()], 0, &mut source);
        for (control, rect) in layout.buttons {
            let (x, y) = rect.center();
            let at = |view: &ImageView| view.pointer_hit(&layout, x.into(), y.into());
            let enabled = control == Control::Close || standalone && control == Control::Open;
            assert_eq!(at(&single) == PointerHit::Pointer, enabled);
            assert_eq!(
                at(&view) == PointerHit::Pointer,
                enabled || control == Control::Next
            );
            assert_eq!(at(&view).action(), None);
        }
        let center = |control| {
            layout
                .buttons
                .iter()
                .find(|(kind, _)| *kind == control)
                .unwrap()
                .1
                .center()
        };
        let (x, y) = center(Control::Next);
        view.input(&layout, &mut source, ImageInput::Press(x.into(), y.into()));
        assert_eq!(view.selected, 1);
        let (x, y) = center(Control::Previous);
        assert!(view.pointer_hit(&layout, x.into(), y.into()) == PointerHit::Pointer);
        assert!(view.pointer_hit(&layout, 210., 220.) == PointerHit::None);
    }
}
