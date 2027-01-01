//! What the compositor keeps for `zwp_tablet_manager_v2`: one subscription per tablet seat
//! resource, with the tools and pads announced on it. The compositor announces them.

mod pad;
mod tool;

pub use pad::Pad;
use stilra_input::tablet::{PadAxes, PadMotion};
pub use tool::Tool;
use wayland_protocols::wp::tablet::zv2::server::zwp_tablet_seat_v2 as seat;
use wayland_server::{DisplayHandle, Resource};

#[derive(Clone, Copy)]
pub enum Hardware {
    Pen { pressure: bool },
    Pad(PadAxes),
}

pub struct Device {
    pub id: usize,
    pub name: String,
    pub hardware: Hardware,
}

pub struct Subscription {
    pub seat: seat::ZwpTabletSeatV2,
    pub display: DisplayHandle,
    pub tools: Vec<(usize, Tool)>,
    pub pads: Vec<(usize, Pad)>,
}

#[derive(Default)]
pub struct Tablets {
    pub devices: Vec<Device>,
    pub subscriptions: Vec<Subscription>,
    pub active: Option<usize>,
}

impl Tablets {
    #[inline]
    pub fn remove(&mut self, device: usize, serial: u32, time: u32) {
        self.devices.retain(|d| d.id != device);

        if self.active == Some(device) {
            self.active = None;
        }

        for subscription in &mut self.subscriptions {
            subscription.pads.retain_mut(|(id, pad)| {
                if *id == device || self.active.is_none() {
                    pad.leave(serial, time);
                }

                if *id == device {
                    pad.object.removed();
                }

                *id != device
            });
            subscription.tools.retain_mut(|(id, tool)| {
                if *id == device {
                    tool.remove(serial, time);
                }

                *id != device
            });
        }
    }

    #[inline]
    pub fn pad_button(&mut self, device: usize, time: u32, button: u32, down: bool) {
        for subscription in &self.subscriptions {
            // perf-ok: small bounded `pads`; linear scan beats building an index
            if let Some((_, pad)) = subscription.pads.iter().find(|(id, _)| *id == device) {
                pad.button(time, button, down);
            }
        }
    }

    #[inline]
    pub fn pad_motion(&mut self, device: usize, time: u32, motion: PadMotion) {
        for subscription in &mut self.subscriptions {
            if let Some((_, pad)) = subscription.pads.iter_mut().find(|(id, _)| *id == device) {
                pad.motion(time, motion);
            }
        }
    }

    #[inline]
    pub fn clear_focus(&mut self, serial: u32, time: u32) {
        self.active = None;

        for subscription in &mut self.subscriptions {
            for (_, tool) in &mut subscription.tools {
                tool.leave(serial, time);
            }

            for (_, pad) in &mut subscription.pads {
                pad.leave(serial, time);
            }
        }
    }

    #[inline]
    pub fn cleanup(&mut self) {
        self.subscriptions.retain_mut(|subscription| {
            subscription
                .tools
                .retain(|(_, tool)| tool.object.is_alive() || tool.tablet.is_alive());
            subscription.pads.retain(|(_, pad)| pad.object.is_alive());
            subscription.seat.is_alive()
                || !subscription.tools.is_empty()
                || !subscription.pads.is_empty()
        });
    }
}
