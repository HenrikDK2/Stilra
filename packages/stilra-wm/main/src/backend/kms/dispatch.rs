use super::{Session, plan::Result};
use crate::state::State;

use stilra_sys_display::evdev;
use wm_core::trace::InputId;

mod chord;
mod noop;
mod release;
mod steps;

#[inline]
fn profile_input(device: &evdev::Device, event: &evdev::InputEvent, slot: usize, id: InputId) {
    stilra_trace::profile::instant!(
        "evdev-input",
        [
            device.event_timestamp_ns(event).unwrap_or(0),
            u64::from(event.kind),
            // EV_KEY includes keyboard input even on routed devices. Only the
            // mouse button range is dispatched as pointer events below.
            if event.kind == 1 && !(272..=279).contains(&event.code) {
                id.value()
            } else {
                u64::from(event.code)
            },
            slot as u64,
        ]
    );
}

impl Session<'_> {
    pub fn dispatch(&mut self, token: u64, s: &mut State) -> Result<()> {
        if token == 6 {
            return self.drm_events(s);
        }

        if let Some(head) = self.heads_mut().find(|head| head.repaint == token) {
            return s.in_view(head.output, |s| head.repaint_wake(s));
        }

        if token == super::hotplug::TOKEN {
            return self.input_nodes_changed(s);
        }

        if token == super::connectors::TOKEN {
            return Ok(self.power_uevent()?);
        }

        if self.monitors.woke(token)? {
            return Ok(());
        }

        if token == super::resume::TOKEN {
            return Ok(self.retry_fired()?);
        }

        let Some(slot) = token
            .checked_sub(super::INPUT_TOKEN_BASE)
            .map(|slot| slot as usize)
        else {
            return Ok(());
        };

        self.seat.read_input(slot, s)
    }
}
