use super::*;

struct Source(u64, TransitionStyle);

impl ImageSource for Source {
    fn load(&mut self, _: &Path) -> u64 {
        self.0 += 1;
        self.0
    }

    fn motion(&self) -> ImageMotion {
        ImageMotion::new(self.1, 220_000_000)
    }

    fn now(&self) -> u64 {
        0
    }
}

fn picture(width: usize, height: usize) -> Option<Picture> {
    Some(Picture {
        width,
        height,
        pixels: vec![0xffaabbcc; width * height],
        levels: Default::default(),
    })
}

fn step(view: &mut ImageView, source: &mut Source, sym: u32) {
    view.input(
        &Layout::new(crate::Rect::new(0, 0, 800, 600), false),
        source,
        ImageInput::Key {
            sym,
            shift: false,
            ctrl: false,
        },
    );
}

#[test]
fn rapid_embedded_switches_publish_only_the_latest_image_and_caption() {
    for style in [
        TransitionStyle::Slide,
        TransitionStyle::Fade,
        TransitionStyle::None,
    ] {
        let mut source = Source(0, style);
        let paths = ["a", "b", "c"].map(PathBuf::from);
        let mut view = ImageView::embedded(paths.into(), 0, &mut source);
        assert!(view.loading());
        assert!(view.receive(1, picture(40, 20), 0));
        assert!(!view.animating());
        step(&mut view, &mut source, 0xff53);
        step(&mut view, &mut source, 0xff53);
        assert!(view.loading());
        assert!(!view.receive(2, picture(20, 40), 1));
        assert_eq!(view.displayed_index(), 0);
        assert_eq!(view.base.as_ref().unwrap().image.width, 40);
        assert!(view.receive(3, picture(11, 7), 2));
        assert_eq!(view.displayed_index(), 2);
        assert_eq!(view.base.as_ref().unwrap().image.width, 11);
        assert!(!view.loading() && !view.animating());
        step(&mut view, &mut source, 0xff53);
        step(&mut view, &mut source, 0xff53);
        step(&mut view, &mut source, 0xff53);
        assert_eq!(view.displayed_index(), 2);
        assert!(!view.loading());
        assert!(!view.receive(5, None, 3));
        assert!(!view.failed);
    }
}

#[test]
fn failed_preview_never_revives_old_pixels_during_navigation() {
    let mut source = Source(0, TransitionStyle::Slide);
    let paths = ["a", "b", "c"].map(PathBuf::from);
    let mut view = ImageView::embedded(paths.into(), 0, &mut source);
    assert!(view.receive(1, picture(12, 24), 0));
    step(&mut view, &mut source, 0xff53);
    assert!(view.receive(2, None, 1));
    assert!(view.failed && view.base.is_none());
    assert_eq!(view.displayed_index(), 1);
    step(&mut view, &mut source, 0xff51);
    assert!(view.loading() && view.base.is_none());
    assert_eq!(view.displayed_index(), 0);
    view.begin_close(2);
    assert!(view.closed(2));
    assert!(!view.receive(3, picture(12, 24), 3));
}

#[test]
fn standalone_keeps_its_configured_motion() {
    let mut source = Source(0, TransitionStyle::Slide);
    let mut view = ImageView::new(vec!["first".into()], 0, &mut source);
    assert!(view.receive(1, picture(12, 24), 0));
    assert!(view.animating());
    view.advance(220_000_000);
    assert!(!view.animating());
}

#[test]
fn returning_to_a_pending_path_rejects_its_earlier_generation() {
    let mut source = Source(0, TransitionStyle::Fade);
    let paths = ["a", "b", "c"].map(PathBuf::from);
    let mut view = ImageView::embedded(paths.into(), 0, &mut source);
    assert!(view.receive(1, picture(10, 10), 0));
    step(&mut view, &mut source, 0xff53);
    step(&mut view, &mut source, 0xff53);
    step(&mut view, &mut source, 0xff51);
    assert!(!view.receive(2, picture(20, 10), 1));
    assert!(view.loading());
    assert_eq!(view.displayed_index(), 0);
    assert!(view.receive(4, picture(40, 10), 2));
    assert!(!view.receive(3, None, 3));
    assert!(!view.failed && !view.loading() && !view.animating());
    assert_eq!(view.displayed_index(), 1);
    assert_eq!(view.base.as_ref().unwrap().image.width, 40);
}
