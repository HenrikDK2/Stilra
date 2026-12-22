mod gestures;

use super::{Control, Heading, ImageInput, ImageSource, ImageView, Layout};
use crate::interact::PointerHit;

impl ImageView {
    fn button_at(&self, layout: &Layout, x: f64, y: f64) -> Option<Control> {
        self.controls(layout)
            .iter()
            .find(|(_, area)| area.contains(x as i32, y as i32))
            .map(|(control, _)| *control)
            .filter(|&control| layout.available(self, control))
    }

    /// The viewer handles presses itself. Hidden and disabled controls leave
    /// the default cursor in both the standalone window and Files preview.
    pub fn pointer_hit(&self, layout: &Layout, x: f64, y: f64) -> PointerHit<usize> {
        if self.button_at(layout, x, y).is_some() {
            PointerHit::Pointer
        } else {
            self.stage_hit(layout, x, y)
        }
    }

    /// The control drawn as hovered, enabled or not.
    fn hovered(&self, layout: &Layout) -> Option<Control> {
        let (x, y) = self.pointer?;

        self.controls(layout)
            .iter()
            .find(|(_, area)| area.contains(x, y))
            .map(|(control, _)| *control)
    }

    /// Of a pointer move, only a button's hover and a dragged picture are visible.
    fn pointer_move(&mut self, layout: &Layout, x: f64, y: f64) {
        let before = self.hovered(layout);
        self.pointer = Some((x as i32, y as i32));
        self.changed |= self.pan.drag.is_some() || self.hovered(layout) != before;

        self.track_outside(layout, x, y);
        self.stage_drag(layout, x, y);
    }

    fn track_outside(&mut self, layout: &Layout, x: f64, y: f64) {
        if let Some((start_x, start_y)) = self.outside_press
            && (layout.card.contains(x as i32, y as i32) || (x - start_x).hypot(y - start_y) > 4.0)
        {
            self.outside_press = None;
        }
    }

    /// Tab to the next enabled control, or the previous one when `backward`.
    fn move_focus(&mut self, layout: &Layout, backward: bool) {
        let mut controls = self
            .controls(layout)
            .into_iter()
            .map(|(control, _)| control)
            .filter(|&control| layout.available(self, control));
        self.focus = if backward {
            controls
                .rev()
                .skip_while(|control| self.focus.is_some_and(|focus| focus != *control))
                .nth(usize::from(self.focus.is_some()))
        } else {
            controls
                .find(|control| self.focus.is_none_or(|focus| focus == *control))
                .and_then(|current| {
                    if self.focus.is_some() {
                        controls.next()
                    } else {
                        Some(current)
                    }
                })
        };
    }

    pub fn input(
        &mut self,
        layout: &Layout,
        source: &mut impl ImageSource,
        event: ImageInput,
    ) -> Option<Control> {
        if let ImageInput::Move(x, y) = event {
            self.pointer_move(layout, x, y);
            return None;
        }

        self.changed = true;
        let mut steps = 1;
        let control = match event {
            ImageInput::Key { sym, shift, ctrl } => match sym {
                0xff1b => Some(Control::Close),
                0xff51 | 0xff52 => Some(Control::Previous),
                0xff53 | 0xff54 => Some(Control::Next),
                0xff09 | 0xfe20 => {
                    self.move_focus(layout, shift || sym == 0xfe20);
                    None
                }
                0xff0d | 0xff8d | 0x20 => self.focus,
                0x6f if ctrl && layout.standalone => Some(Control::Open),
                _ => {
                    self.zoom_key(layout, source, sym);
                    None
                }
            },
            ImageInput::Leave => {
                self.pointer = None;
                self.outside_press = None;
                self.pan.drag = None;
                self.scroll = Default::default();
                None
            }
            ImageInput::Scroll { axes, ctrl } => {
                if self.zoom_scroll(layout, source, axes, ctrl).is_some() {
                    return None;
                }

                let (_, vertical) = axes;
                let delta = self
                    .scroll
                    .steps(vertical.pixels, vertical.notches, vertical.stop);
                steps = delta.unsigned_abs() as usize;
                match delta {
                    0 => None,
                    1.. => Some(Control::Next),
                    _ => Some(Control::Previous),
                }
            }
            ImageInput::Release(x, y) => {
                self.track_outside(layout, x, y);
                self.pan.drag = None;
                self.outside_press.take().map(|_| Control::Close)
            }
            ImageInput::Press(x, y) => {
                self.focus = None;
                self.outside_press = (!layout.standalone
                    && !layout.card.contains(x as i32, y as i32))
                .then_some((x, y));
                let control = self.button_at(layout, x, y);

                if control.is_none() {
                    self.stage_press(layout, source, (x, y));
                }

                control
            }
            ImageInput::Move(..) => None,
            ImageInput::PinchBegin(..)
            | ImageInput::Pinch(_)
            | ImageInput::PinchEnd
            | ImageInput::PinchCancel => {
                self.pinch(layout, source, event);
                None
            }
        };

        let control = control?;

        match control {
            Control::Previous | Control::Next => {
                if let Some(index) = self.step_target(control, steps) {
                    let heading = if control == Control::Next {
                        Heading::Next
                    } else {
                        Heading::Previous
                    };
                    self.select(index, heading, source);
                }

                None
            }
            Control::Zoom => {
                if let Some(geometry) = self.geometry(layout) {
                    self.pan.halt();
                    self.zoom.toggle(geometry, source.now(), (0.0, 0.0));
                }

                None
            }
            Control::Open | Control::Close => layout.available(self, control).then_some(control),
        }
    }
}
