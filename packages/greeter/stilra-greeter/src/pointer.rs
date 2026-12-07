use super::{App, Stage};
use stilra_app::{
    lock_screen::sign_in::{Control, Layout, PointerTarget},
    ui::interact::{PointerFeedback, PointerHit},
};

use stilra_wlclient::{
    BUTTON_LEFT, Globals, OutputId, PointerEvent,
    cursor_shapes::{
        wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
        wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    },
    monotonic_ns,
    wayland_client::{QueueHandle, delegate_noop},
};

delegate_noop!(App: ignore WpCursorShapeManagerV1);
delegate_noop!(App: ignore WpCursorShapeDeviceV1);

pub(super) struct Feedback {
    shapes: Option<WpCursorShapeManagerV1>,
    pub tint: PointerFeedback<(OutputId, PointerTarget)>,
    pub moving: bool,
}

impl Feedback {
    pub fn new(globals: &Globals, queue: &QueueHandle<App>) -> Self {
        Self {
            shapes: globals.try_bind(queue, 1),
            tint: PointerFeedback::default(),
            moving: false,
        }
    }

    fn update(&mut self, hit: Option<(OutputId, PointerTarget)>) -> bool {
        self.tint.track(hit, monotonic_ns())
    }
}

impl App {
    pub(super) fn sign_in_pointer(&mut self, output: OutputId, event: PointerEvent) {
        let point = match event {
            PointerEvent::Enter { x, y }
            | PointerEvent::Move { x, y }
            | PointerEvent::Button { x, y, .. } => Some((x as i32, y as i32)),
            PointerEvent::Leave => None,
            PointerEvent::Scroll { .. } => return,
        };

        let (_, hit) = point.map_or((false, None), |(x, y)| self.sign_in_target(output, x, y));

        if self.seat.keyboard_focus() == Some(output) {
            let edited = if let Some(picker) = &mut self.picker {
                self.painting.text_pointer(picker.field(), event)
            } else {
                hit != Some(PointerTarget::Control(Control::Submit))
                    && self.answer_focused()
                    && self.painting.text_pointer(&mut self.secret, event)
            };

            if edited {
                self.screens.invalidate();
            }
        }

        let target = hit.map(|action| (output, action));

        if let PointerEvent::Button {
            button: BUTTON_LEFT,
            pressed,
            ..
        } = event
        {
            let target = target.map_or(PointerHit::None, PointerHit::Action);
            let (changed, activated) = self.pointer.tint.button(target, pressed, monotonic_ns());

            if changed {
                self.screens.invalidate();
            }

            if let Some((_, hit)) = activated {
                self.activate_pointer(hit);
            } else if !pressed && self.menu.is_some() && hit.is_none() {
                self.menu = None;
                self.screens.invalidate();
            }
        }

        let (text, hit) = point.map_or((false, None), |(x, y)| self.sign_in_target(output, x, y));
        let target = hit.map(|hit| (output, hit));

        if self.pointer.update(target) {
            self.screens.invalidate();
        }

        if point.is_some() {
            let shape = if text || hit == Some(PointerTarget::Control(Control::Answer)) {
                Shape::Text
            } else if target.is_some() {
                Shape::Pointer
            } else {
                Shape::Default
            };
            self.seat
                .set_pointer_cursor(self.pointer.shapes.as_ref(), &self.queue, shape);
        }
    }

    fn sign_in_target(
        &mut self,
        output: OutputId,
        x: i32,
        y: i32,
    ) -> (bool, Option<PointerTarget>) {
        let hit = self.sign_in_hit(output, x, y);

        if self.seat.keyboard_focus() != Some(output) {
            return (false, hit);
        }

        let submit = hit == Some(PointerTarget::Control(Control::Submit));

        let text = if let Some(picker) = &mut self.picker {
            picker.field().pointer_over(x, y)
        } else {
            self.answer_focused()
                && (self.secret.pointer_dragging() || (!submit && self.secret.pointer_over(x, y)))
        };

        if text { (true, None) } else { (false, hit) }
    }

    fn sign_in_hit(&self, output: OutputId, x: i32, y: i32) -> Option<PointerTarget> {
        let layout = Layout::new(self.screens.size(output)?, self.suspend);

        if let Some(picker) = &self.picker {
            return picker
                .view(&self.user_labels)
                .hit(&layout, x, y)
                .map(PointerTarget::Account);
        }

        if let Some(cursor) = self.menu {
            return layout
                .session_at(x, y, cursor, self.sessions.len())
                .map(PointerTarget::Session);
        }

        if self.stage == Stage::Choose
            && self.other.is_none()
            && let Some(position) = self
                .screens
                .view(output)
                .and_then(|view| view.account_position())
            && let Some(index) = layout.account_at(x, y, position, self.users.len())
        {
            return Some(PointerTarget::Carousel(index));
        }

        let submit_visible = Self::answer(self.stage, &self.secret, self.caps).submit_visible();

        layout
            .hit(x, y, submit_visible)
            .filter(|&control| self.enabled().any(|enabled| enabled == control))
            .map(PointerTarget::Control)
    }

    fn activate_pointer(&mut self, hit: PointerTarget) {
        match hit {
            PointerTarget::Session(index) => self.select_session(index),
            PointerTarget::Account(action) => self.account_action(action),
            PointerTarget::Carousel(index) => self.switch_account(index),
            PointerTarget::Control(control) => {
                self.focus = control;

                if control == Control::Answer {
                    self.screens.invalidate();
                } else {
                    self.activate();
                }
            }
        }
    }
}
