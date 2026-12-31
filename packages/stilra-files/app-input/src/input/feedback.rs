use files_app_nav::prelude::*;
use files_app_ops::prelude::*;
use files_app_state::{App, Host, input::FeedbackAction as Action, window::Role};
use files_dialogs::layout::HeaderButton;
use files_picker as picker;
use stilra_app::{
    ui::interact::PointerHit,
    wl::{BUTTON_LEFT, PointerEvent, cursor_shapes::wp_cursor_shape_device_v1::Shape},
};
use stilra_sys::time::monotonic_ns;

use super::{
    details::DetailsInputImpl, dialog_move::DialogMoveImpl, sidebar_grip::SidebarGripImpl,
};
use crate::network::pointer::NetworkPointerImpl;

pub trait FeedbackImpl {
    fn refresh_main_feedback(&mut self);
    fn update_main_feedback(&mut self, event: PointerEvent) -> (bool, bool);
    fn main_pointer_target(&mut self, x: i32, y: i32) -> PointerHit<Action>;
}

impl<D: Host> FeedbackImpl for App<D> {
    fn refresh_main_feedback(&mut self) {
        if self.seat.pointer_focus() == Some(Role::Main) {
            let (x, y) = self.seat.position();
            let event = PointerEvent::Move { x, y };
            if !self.viewer_input(stilra_app::overlay::Input::Pointer(event))
                && !self.network_pointer(event)
            {
                self.update_main_feedback(event);
            }
        }
    }

    fn update_main_feedback(&mut self, event: PointerEvent) -> (bool, bool) {
        if matches!(event, PointerEvent::Scroll { .. }) {
            return (false, false);
        }

        let point = event.position();
        let details = point.and_then(|(x, y)| {
            self.sidebar_grip_cursor(x, y)
                .or_else(|| self.details_cursor(x, y))
        });

        let divider = self.divider_hover(point);

        if divider != self.input.divider_active {
            self.input.divider_active = divider;
            self.damage.add(self.layout.columns);
        }

        let hit = match (details, point) {
            (None, Some((x, y))) => self.main_pointer_target(x as i32, y as i32),
            _ => PointerHit::None,
        };

        let shape = self
            .modal_cursor()
            .or(details)
            .unwrap_or_else(|| stilra_app::pointer::shape(hit));
        let action = hit.action();
        let feedback = &mut self.input.header_feedback;
        let previous = feedback.tint.hovered();

        let now = monotonic_ns();

        let (changed, consumed, activated) = match event {
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed,
                ..
            } => {
                let (changed, activated) = feedback.tint.button(hit, pressed, now);
                let activated = activated.filter(|key| key.release_activates());
                (
                    changed,
                    pressed && action.is_some_and(Action::release_activates) || activated.is_some(),
                    activated,
                )
            }
            _ => (feedback.tint.track(action, now), false, None),
        };

        if changed {
            for target in [previous, action].into_iter().flatten() {
                match target {
                    Action::Header(_) | Action::View(_) => self.damage.add(self.layout.header),
                    Action::Picker(picker::Target::Footer(_) | picker::Target::Filter) => {
                        self.damage.add(self.layout.footer)
                    }
                    Action::Picker(_) => self.damage.add(self.layout.full),
                    Action::Flash(_) | Action::Operation(_) => self.damage.add(self.layout.full),
                    Action::Sidebar(area) => self.damage.add(area),
                    Action::Row(_) | Action::Path => {}
                }
            }
        }

        if point.is_some() {
            self.seat.set_pointer_cursor(
                self.window.cursor_shapes.as_ref(),
                &self.window.shell.queue,
                shape,
            );

            if details != feedback.details_shape
                || details.is_some() && matches!(event, PointerEvent::Enter { .. })
            {
                let shape = details.unwrap_or(Shape::Default);
                self.trace
                    .emit(format_args!("files-details-cursor {shape:?}"));
            }
        }

        feedback.details_shape = details;

        (consumed, activated.is_some())
    }

    fn main_pointer_target(&mut self, x: i32, y: i32) -> PointerHit<Action> {
        if self.input.marquee.is_some() && !self.modal_open() {
            return PointerHit::Crosshair;
        }

        if self.seat.keyboard_focus() == Some(Role::Main)
            && !self.picker.as_ref().is_some_and(|picker| picker.modal())
            && (self.ops.over_password(x, y)
                || self
                    .focused_text_edit()
                    .is_some_and(|(_, edit)| edit.pointer_over(x, y)))
        {
            return PointerHit::Text;
        }

        if self.menu.is_some() {
            return PointerHit::None;
        }

        if self.flash.open() {
            return self
                .flash
                .pointer_target(self.layout, x, y)
                .map_or(PointerHit::None, |key| {
                    PointerHit::Action(Action::Flash(key))
                });
        }

        if let Some(key) = self
            .ops
            .pointer_target(self.layout, self.window.dialog_card, x, y)
        {
            return PointerHit::Action(Action::Operation(key));
        }

        if self.ops.overlays_list() {
            return PointerHit::None;
        }

        if let Some(picker) = &self.picker {
            match picker.pointer_target(self.layout.footer, x, y, || self.picker_enabled()) {
                picker::PointerTarget::Text => return PointerHit::Text,
                picker::PointerTarget::Captured(target) => {
                    return target.map_or(PointerHit::None, |key| {
                        PointerHit::Action(Action::Picker(key))
                    });
                }
                picker::PointerTarget::Outside => {}
            }
        }

        let header = HeaderButton::ALL.into_iter().find(|&button| {
            self.layout.header_button(button).contains(x, y) && self.header_button_enabled(button)
        });

        header
            .map(Action::Header)
            .or_else(|| {
                self.view_toggle
                    .hit(self.layout.view_toggle(), x, y)
                    .map(Action::View)
            })
            .or_else(|| self.list.hit(self.layout, x, y).map(Action::Row))
            .or_else(|| {
                self.sidebar
                    .pointer_target(self.layout.sidebar, (x, y))
                    .map(Action::Sidebar)
            })
            .or_else(|| self.layout.path.contains(x, y).then_some(Action::Path))
            .map_or(PointerHit::None, PointerHit::Action)
    }
}
