//! The pointer a journey moves over the greeter, and the feedback each control owes it.

use stilra_journey::{
    BUTTON_LEFT, Frame, Journey, Rect, frame,
    lockgreet::{SHAPE_DEFAULT, SHAPE_POINTER, Shapes},
};

/// Where the pointer rests between controls: on the background, clear of every control.
pub const REST: (i32, i32) = (180, 445);

pub fn crop((x, y): (i32, i32)) -> Rect {
    [x - 9, y - 6, 18, 12]
}

/// Pointer input on one greeter, with its cursor-shape requests read forward.
pub struct Pointer {
    greeter: usize,
    shapes: Shapes,
}

impl Pointer {
    pub fn new(greeter: usize) -> Self {
        Self {
            greeter,
            shapes: Shapes::default(),
        }
    }

    pub fn move_to(journey: &mut Journey, (x, y): (i32, i32)) {
        journey.pointer_to(x, y);
    }

    fn button(journey: &mut Journey, down: bool) {
        journey.button(BUTTON_LEFT, down);
    }

    pub fn cursor(&mut self, journey: &mut Journey, shape: u32) {
        let (greeter, shapes) = (self.greeter, &mut self.shapes);
        journey.until(&format!("cursor shape {shape}"), |journey| {
            shapes.next(journey.app(greeter), shape)
        });
    }

    pub fn click(journey: &mut Journey, point: (i32, i32)) {
        Self::move_to(journey, point);
        Self::button(journey, true);
        Self::button(journey, false);
    }

    /// `greeter_cases.py` `feedback`: hover with the pointer cursor, press, leave (press
    /// cancelled, plain look), return (hover look, not pressed), release, leave.
    pub fn feedback(&mut self, journey: &mut Journey, point: (i32, i32)) -> Frame {
        let area = crop(point);
        let before = journey.frame();
        let what = format!("{point:?}");
        Self::move_to(journey, point);
        self.cursor(journey, SHAPE_POINTER);
        let hover = journey.until_frame(&format!("hover at {what}"), |frame| {
            frame::max_difference(frame, &before, area) > 3
        });
        Self::button(journey, true);
        journey.until_frame(&format!("press at {what}"), |frame| {
            frame::max_difference(frame, &hover, area) > 2
        });
        Self::move_to(journey, REST);
        self.cursor(journey, SHAPE_DEFAULT);
        journey.until_frame(&format!("press cancelled at {what}"), |frame| {
            frame::max_difference(frame, &before, area) <= 2
        });
        Self::move_to(journey, point);
        self.cursor(journey, SHAPE_POINTER);
        journey.until_frame(&format!("hover again at {what}"), |frame| {
            frame::max_difference(frame, &hover, area) <= 2
        });
        Self::button(journey, false);
        Self::move_to(journey, REST);
        self.cursor(journey, SHAPE_DEFAULT);
        journey.until_frame(&format!("plain again at {what}"), |frame| {
            frame::max_difference(frame, &before, area) <= 2
        })
    }
}
