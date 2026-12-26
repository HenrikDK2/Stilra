use super::{App, Stage};
use stilra_app::ui::interact::{PointerFeedback, PointerHit};
use stilra_lock_screen::sign_in::{self, Control, PointerTarget};

use stilra_wlclient::{
    BUTTON_LEFT, Globals, OutputId, PointerEvent,
    cursor_shapes::{
        wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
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
            PointerEvent::Scroll {
                vertical, notches, ..
            } => {
                if self.screens.content() == Some(output)
                    && scroll_session(
                        &mut self.sessions.menu,
                        self.sessions.list.len(),
                        if vertical == 0. { notches.1 } else { vertical },
                    )
                {
                    self.screens.invalidate_content();
                    self.refresh_sign_in_cursor();
                }

                return;
            }
            PointerEvent::Pinch { .. } => return,
        };

        // The other monitors show nothing to point at or to click.
        if self.screens.content() != Some(output) {
            return self.retarget_sign_in(output, point);
        }

        let hit = point.map_or(PointerHit::None, |(x, y)| self.sign_in_target(output, x, y));

        if self.seat.keyboard_focus().is_some() {
            let edited = if let Some(picker) = &mut self.accounts.picker {
                self.painting.text_pointer(picker.field(), event)
            } else {
                hit.action() != Some((output, PointerTarget::Control(Control::Submit)))
                    && self.answer_focused()
                    && self.painting.text_pointer(&mut self.secret, event)
            };

            if edited {
                self.screens.invalidate_content();
            }
        }

        if let PointerEvent::Button {
            button: BUTTON_LEFT,
            pressed,
            ..
        } = event
        {
            let (changed, activated) = self.pointer.tint.button(hit, pressed, monotonic_ns());

            if changed {
                self.screens.invalidate_content();
            }

            if let Some((_, hit)) = activated {
                self.activate_pointer(hit);
            } else if !pressed && self.sessions.menu.is_some() && hit.action().is_none() {
                self.sessions.menu = None;
                self.screens.invalidate_content();
            }
        }

        self.retarget_sign_in(output, point);
    }

    pub(super) fn refresh_sign_in_cursor(&mut self) {
        if let Some(output) = self.seat.pointer_focus() {
            let (x, y) = self.seat.position();
            self.retarget_sign_in(output, Some((x as i32, y as i32)));
        }
    }

    fn retarget_sign_in(&mut self, output: OutputId, point: Option<(i32, i32)>) {
        let hit = point.map_or(PointerHit::None, |(x, y)| self.sign_in_target(output, x, y));
        if self.pointer.update(hit.action()) {
            self.screens.invalidate_content();
        }
        if point.is_some() {
            self.seat.set_pointer_cursor(
                self.pointer.shapes.as_ref(),
                &self.queue,
                stilra_app::pointer::shape(cursor(hit)),
            );
        }
    }

    fn sign_in_target(
        &mut self,
        output: OutputId,
        x: i32,
        y: i32,
    ) -> PointerHit<(OutputId, PointerTarget)> {
        if self.screens.content() != Some(output) {
            return PointerHit::None;
        }

        let hit = self.sign_in_hit(output, x, y);
        let submit = hit == Some(PointerTarget::Control(Control::Submit));
        let text = self.seat.keyboard_focus().is_some()
            && if let Some(picker) = &mut self.accounts.picker {
                picker.field().pointer_over(x, y)
            } else {
                self.answer_focused()
                    && (self.secret.pointer_dragging()
                        || (!submit && self.secret.pointer_over(x, y)))
            };

        if text {
            PointerHit::Text
        } else {
            hit.map_or(PointerHit::None, |hit| PointerHit::Action((output, hit)))
        }
    }

    fn sign_in_hit(&self, output: OutputId, x: i32, y: i32) -> Option<PointerTarget> {
        let layout = sign_in::layout(self.screens.size(output)?, self.suspend);

        if let Some(picker) = &self.accounts.picker {
            return picker
                .view(&self.accounts.labels)
                .hit(&layout, x, y)
                .map(PointerTarget::Account);
        }

        if let Some(cursor) = self.sessions.menu {
            return layout
                .session_at(x, y, cursor, self.sessions.list.len())
                .map(PointerTarget::Session);
        }

        if self.stage == Stage::Choose
            && self.accounts.other.is_none()
            && let Some(position) = self
                .screens
                .view(output)
                .and_then(|view| view.account_position())
            && let Some(index) = layout.account_at(x, y, position, self.accounts.users.len())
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
                    self.screens.invalidate_content();
                } else {
                    self.activate();
                }
            }
        }
    }
}

fn cursor(hit: PointerHit<(OutputId, PointerTarget)>) -> PointerHit<(OutputId, PointerTarget)> {
    match hit {
        PointerHit::Action((_, PointerTarget::Control(Control::Answer))) => PointerHit::Text,
        _ => hit,
    }
}

#[test]
fn visible_submit_replaces_the_text_cursor_only_when_enabled() {
    let layout = sign_in::Layout::new(480, 480, false);
    let (x, y) = (0..480)
        .flat_map(|x| (0..480).map(move |y| (x, y)))
        .find(|&(x, y)| {
            layout.hit(x, y, true) == Some(Control::Submit)
                && layout.hit(x, y, false) == Some(Control::Answer)
        })
        .unwrap();
    let hit = |visible, enabled| {
        cursor(
            layout
                .hit(x, y, visible)
                .filter(|_| enabled)
                .map_or(PointerHit::None, |control| {
                    PointerHit::Action((1, PointerTarget::Control(control)))
                }),
        )
    };
    assert!(hit(false, true) == PointerHit::Text);
    assert!(hit(true, true) == PointerHit::Action((1, PointerTarget::Control(Control::Submit))));
    assert!(hit(true, false) == PointerHit::None);
    assert!(cursor(PointerHit::Text) == PointerHit::Text);
}

fn scroll_session(menu: &mut Option<usize>, count: usize, vertical: f64) -> bool {
    let Some(cursor) = menu else {
        return false;
    };

    let old = *cursor;
    if vertical > 0. {
        *cursor = cursor.saturating_add(1).min(count.saturating_sub(1));
    } else if vertical < 0. {
        *cursor = cursor.saturating_sub(1);
    }
    old != *cursor
}

#[test]
fn scrolling_reaches_later_session_hit_targets() {
    for (width, height) in [(800, 600), (480, 380)] {
        let layout = sign_in::Layout::new(width, height, false);
        let mut menu = Some(0);
        for _ in 0..8 {
            assert!(scroll_session(&mut menu, 9, 1.));
        }

        assert!(
            (0..height)
                .any(|y| (0..width).any(|x| layout.session_at(x, y, menu.unwrap(), 9) == Some(8)))
        );
        assert!(!scroll_session(&mut menu, 9, 1.));
        assert!(scroll_session(&mut menu, 9, -1.));
        assert_eq!(menu, Some(7));
    }
}
