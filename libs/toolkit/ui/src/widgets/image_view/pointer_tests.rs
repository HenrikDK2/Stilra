//! A pointer move asks for a repaint exactly when it changes the picture on screen.

use super::*;
use crate::{Rect, Shapes, Text, Theme, Widgets};

const SIZE: (i32, i32) = (640, 420);

struct Source;

impl ImageSource for Source {
    fn load(&mut self, _: &Path) -> u64 {
        1
    }

    fn motion(&self) -> ImageMotion {
        ImageMotion::new(TransitionStyle::None, 0)
    }

    fn now(&self) -> u64 {
        0
    }
}

struct Screen {
    layout: Layout,
    view: ImageView,
    shapes: Shapes,
    text: Text,
    shown: Vec<u32>,
}

impl Screen {
    fn new(standalone: bool) -> Self {
        let (width, height) = (400, 900);
        let mut view = ImageView::new(vec!["a".into(), "b".into()], 0, &mut Source);
        let picture = Picture {
            width,
            height,
            pixels: (0..width * height)
                .map(|index| 0xff00_0000 | (index as u32 * 97))
                .collect(),
            levels: Default::default(),
        };
        assert!(view.receive(1, Some(picture), 0));

        let mut screen = Self {
            layout: Layout::new(Rect::new(0, 0, SIZE.0, SIZE.1), standalone),
            view,
            shapes: Shapes::default(),
            text: Text::hermetic(),
            shown: Vec::new(),
        };
        screen.shown = screen.paint();
        screen
    }

    fn paint(&mut self) -> Vec<u32> {
        let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
        let theme = Theme::default();
        Widgets::new(&mut self.text, &theme, &mut self.shapes).draw(
            &mut pixels,
            Rect::new(0, 0, SIZE.0, SIZE.1),
            Scale::default(),
            |brush| self.view.paint(brush, &self.layout, 0),
        );
        pixels
    }

    /// Sends `event`; whether the view asked for a repaint and whether one would differ.
    fn send(&mut self, event: ImageInput) -> (bool, bool) {
        self.view.input(&self.layout, &mut Source, event);
        let asked = self.view.take_changed();
        let next = self.paint();
        let differs = next != self.shown;
        self.shown = next;
        (asked, differs)
    }
}

#[test]
fn a_move_repaints_only_when_a_button_lights_up_or_dims() {
    for standalone in [false, true] {
        let mut screen = Screen::new(standalone);
        let header = screen.layout.button(Control::Close).center().1;
        let mut repaints = 0;

        // Along the buttons, then down through the picture.
        let along = (0..SIZE.0).step_by(4).map(|x| (x, header));
        let down = (0..SIZE.1).step_by(20).map(|y| (SIZE.0 / 2, y));

        for (x, y) in along.chain(down) {
            let (asked, differs) = screen.send(ImageInput::Move(x.into(), y.into()));
            assert!(asked || !differs, "missed a change at {x},{y}");
            repaints += usize::from(asked);
        }

        // Each of up to five buttons is entered and left once, and one again on the way down.
        assert!((4..=12).contains(&repaints), "{repaints} repaints");
    }
}

#[test]
fn dragging_a_zoomed_picture_repaints_and_its_release_ends_that() {
    let mut screen = Screen::new(true);
    let (x, y) = screen.layout.stage.center();
    let at = |by: i32| (f64::from(x + by), f64::from(y + by));
    let zoom = ImageInput::Key {
        sym: 0x31,
        shift: false,
        ctrl: false,
    };

    assert_eq!(screen.send(zoom), (true, true));
    assert!(screen.send(ImageInput::Press(at(0).0, at(0).1)).0);
    assert_eq!(
        screen.send(ImageInput::Move(at(9).0, at(9).1)),
        (true, true)
    );
    assert!(screen.send(ImageInput::Release(at(9).0, at(9).1)).0);
    assert_eq!(
        screen.send(ImageInput::Move(at(20).0, at(20).1)),
        (false, false)
    );
}
