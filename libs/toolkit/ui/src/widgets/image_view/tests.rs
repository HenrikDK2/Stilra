use super::*;
use crate::{Rect, Scale, Shapes, Text, Theme, Widgets};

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
    let mut view = ImageView::new(vec![], 0, &mut source);
    let bounds = Rect::new(0, 0, 800, 600);
    let layout = Layout::new(bounds, false);
    let mut input = |event| view.input(&layout, &mut source, event);

    for cancel in [
        ImageInput::Leave,
        ImageInput::Move(20.0, 80.0),
        ImageInput::Move(33.0, 80.0),
    ] {
        assert!(input(ImageInput::Press(31.0, 80.0)).is_none());
        assert!(input(cancel).is_none());
        assert!(input(ImageInput::Release(31.0, 80.0)).is_none());
    }

    assert!(input(ImageInput::Press(50.0, 80.0)).is_none());
    assert!(input(ImageInput::Release(30.0, 80.0)).is_none());
    assert!(input(ImageInput::Press(20.0, 80.0)).is_none());
    assert!(input(ImageInput::Release(21.0, 80.0)) == Some(Control::Close));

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
    };

    let red = 0xffff0000;
    let green = 0xff00ff00;
    view.decoded(0, Some(frame(2, 1, red)), 0);
    view.advance(220_000_000);
    view.decoded(1, Some(frame(1, 2, green)), 220_000_000);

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

    // The 222 × 200 stage fits the wide frame to width and the tall one to height.
    let height = |x: usize, color| {
        pixels
            .as_chunks::<296>()
            .0
            .iter()
            .filter(|row| row[x] == color)
            .count()
    };

    assert_eq!(height(52, red), 0);
    assert_eq!(height(80, red), 111);
    assert_eq!(height(224, green), 200);
}
