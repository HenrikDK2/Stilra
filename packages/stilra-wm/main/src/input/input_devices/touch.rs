//! Wayland touch sequences: hit test, popup dismissal, focus and grabs here;
//! contact bookkeeping and `wl_touch` delivery in `wm_input::touch`.

use crate::handlers::selection::dnd_grab::DndGrabState as _;
use crate::handlers::selection::dnd_grab::Grab;
use crate::handlers::shell::xdg_shell::popup::PopupState as _;
use crate::input::pointer::follow::PointerFollowState as _;
use crate::render::animation::indicator::AnimationIndicatorState as _;
use crate::state::State;
use crate::window_management::arrange::ArrangeState as _;
use stilra_input::Event;
use wm_focus::hit::PointerHitState as _;
use wm_input::touch;
pub(crate) use wm_input::touch::Touch;

pub(crate) trait TouchState {
    fn cancel_touch_device(&mut self, device: usize);

    fn cancel_touches(&mut self);

    fn cleanup_touch(&mut self);
}

impl TouchState for State {
    fn cancel_touch_device(&mut self, device: usize) {
        self.dnd_touch_end(device, None);
        touch::cancel_device(&mut self.seat.touches, device);
    }

    fn cancel_touches(&mut self) {
        self.cancel_touch_drag();
        touch::cancel_all(&mut self.seat.touches);
    }

    fn cleanup_touch(&mut self) {
        touch::cleanup(&mut self.seat.touches);
    }
}

pub(super) trait TouchStateParent {
    /// An absolute pointer position is returned, not applied: the caller moves the pointer.
    fn touch_event(
        &mut self,
        device: usize,
        time: u32,
        output: usize,
        event: Event,
    ) -> Option<(f64, f64)>;
}

impl TouchStateParent for State {
    fn touch_event(
        &mut self,
        device: usize,
        time: u32,
        output: usize,
        event: Event,
    ) -> Option<(f64, f64)> {
        let output = &self.outputs[output];
        let (width, height) = output.native_size();
        let point = |x: f64, y: f64| {
            output.native_to_canvas((x * f64::from(width - 1), y * f64::from(height - 1)))
        };

        match event {
            Event::AbsoluteMotion { x, y } => return Some(point(x, y)),
            Event::TouchDown { slot, x, y } => self.touch_down(device, slot, time, point(x, y)),
            Event::TouchMotion { slot, x, y } => self.touch_motion(device, slot, time, point(x, y)),
            Event::TouchUp { slot } => self.touch_up(device, slot, time),
            Event::TouchCancel => self.cancel_touch_device(device),
            Event::TouchFrame => touch::frame(&mut self.seat.touches),
            _ => {}
        }
        None
    }
}

trait TouchStateLocal {
    fn touch_down(&mut self, device: usize, slot: u32, time: u32, point: (f64, f64));

    fn touch_motion(&mut self, device: usize, slot: u32, time: u32, point: (f64, f64));

    fn touch_up(&mut self, device: usize, slot: u32, time: u32);
}

impl TouchStateLocal for State {
    fn touch_down(&mut self, device: usize, slot: u32, time: u32, point: (f64, f64)) {
        let target = self.input_target(point).map(|target| {
            let rect = target.buffer_rect();
            (
                target.focusable_window(),
                target.obj.clone(),
                target.scale.local_point(point, (rect.x, rect.y)),
            )
        });

        if self.focused.as_ref() != target.as_ref().map(|(_, surface, _)| surface)
            && self.dismiss_popup()
        {
            return;
        }

        let Some((window, surface, local)) = target else {
            return;
        };

        if let Some(window) = window
            && self.model.current() != Some(window)
            && !self.focus_locked()
        {
            self.pointer_focus(window);
            self.arrange();
        }

        self.serial = self.serial.wrapping_add(1);

        if touch::serves(&self.seat.touches, &surface) {
            self.record_grab(
                surface.clone(),
                Grab::Touch {
                    device,
                    slot,
                    point,
                },
            );
        }

        touch::down(
            &mut self.seat.touches,
            (device, slot),
            self.serial,
            time,
            &surface,
            local,
        );
    }

    fn touch_motion(&mut self, device: usize, slot: u32, time: u32, point: (f64, f64)) {
        if self.dnd_touch_motion(device, slot, time, point) {
            return;
        }

        let surfaces = &self.surfaces;
        touch::motion(&mut self.seat.touches, (device, slot), time, |down| {
            let surface = surfaces
                .iter()
                .find(|s| s.obj == *down && s.rect.is_some())?;
            let rect = surface.buffer_rect();

            Some(surface.scale.local_point(point, (rect.x, rect.y)))
        });
    }

    fn touch_up(&mut self, device: usize, slot: u32, time: u32) {
        if self.dnd_touch_end(device, Some(slot)) {
            return;
        }

        self.serial = self.serial.wrapping_add(1);
        touch::up(&mut self.seat.touches, (device, slot), self.serial, time);
    }
}
