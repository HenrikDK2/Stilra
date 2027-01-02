//! Device removal and seat reset retire the source before its id can be reused.
use crate::handlers::seat::tablet::SeatTabletState as _;
use crate::input::input_devices::DeviceApplyStateParent as _;
use crate::input::input_devices::touch::TouchState as _;
use crate::input::input_devices::touch::TouchStateParent as _;
use crate::input::ownership::OwnershipState as _;
use crate::input::pointer_gestures::GestureDeliveryState as _;
use crate::state::contracts::SeatPointerGesturesState as _;
use crate::{input::ownership::Source, state::State};
use stilra_input::Event;

pub(crate) trait DeviceLifecycleState {
    fn remove_input_device(&mut self, id: usize);

    fn reset_input_devices(&mut self);
}

impl DeviceLifecycleState for State {
    fn remove_input_device(&mut self, id: usize) {
        let time = (stilra_sys::time::monotonic_ns() / 1_000_000) as u32;
        self.cancel_touch_device(id);
        self.cancel_device_swipe(id, time);
        self.serial = self.serial.wrapping_add(1);
        self.seat.handlers.tablets.remove(id, self.serial, time);
        self.retire_sources(time, |source| *source == Source::Routed(id));
        self.seat.devices.remove(id);
        if let Some(wheel) = self.seat.handlers.wheel_remainders.get_mut(id) {
            *wheel = [0; 2];
        }
    }

    fn reset_input_devices(&mut self) {
        self.cancel_touches();
        self.cancel_workspace_swipe();
        let mut events = Vec::new();
        self.seat
            .devices
            .reset(&mut |id, event| events.push((id, event)));
        for (id, event) in events {
            match event {
                Event::Tablet(frame) => self.tablet_frame(id, 0, 0, frame),
                Event::TabletPadMotion(motion) => {
                    self.seat.handlers.tablets.pad_motion(id, 0, motion)
                }
                Event::TabletPadButton { button, down } => {
                    self.seat.handlers.tablets.pad_button(id, 0, button, down)
                }
                Event::TouchCancel | Event::TouchUp { .. } | Event::TouchFrame => {
                    self.touch_event(id, 0, 0, event);
                }
                _ => self.apply_input(id, 0, 0, event, false),
            }
        }
        self.seat.handlers.wheel_remainders.fill([0; 2]);
    }
}
