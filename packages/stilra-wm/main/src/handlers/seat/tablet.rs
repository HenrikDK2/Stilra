//! Tablet seat subscriptions and device registration.

use crate::handlers::user_data::Data;
mod pad;
mod tool;

use self::pad::Pad;
use crate::handlers::*;
use stilra_input::tablet::{PadAxes, PadMotion, TabletFrame};
use tool::Tool;
use wayland_protocols::wp::tablet::zv2::server::{
    zwp_tablet_manager_v2 as manager, zwp_tablet_pad_group_v2 as group,
    zwp_tablet_pad_ring_v2 as ring, zwp_tablet_pad_strip_v2 as strip, zwp_tablet_pad_v2 as pad_v2,
    zwp_tablet_seat_v2 as seat, zwp_tablet_tool_v2 as tool_v2, zwp_tablet_v2 as tablet,
};

global!(manager::ZwpTabletManagerV2);
requests!(seat::ZwpTabletSeatV2);
requests!(tablet::ZwpTabletV2);
requests!(tool_v2::ZwpTabletToolV2);
requests!(pad_v2::ZwpTabletPadV2);
requests!(group::ZwpTabletPadGroupV2);
requests!(ring::ZwpTabletPadRingV2);
requests!(strip::ZwpTabletPadStripV2);

impl Dispatch<manager::ZwpTabletManagerV2, Data<()>> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &manager::ZwpTabletManagerV2,
        request: manager::Request,
        _: &Data<()>,
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let manager::Request::GetTabletSeat { tablet_seat, .. } = request {
            state
                .seat
                .handlers
                .tablets
                .subscribe(init.init(tablet_seat, Data(())), display.clone());
        }
    }
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::ZwpTabletManagerV2, _>(1, Data(()));
}

#[derive(Clone, Copy)]
pub(crate) enum Hardware {
    Pen { pressure: bool },
    Pad(PadAxes),
}

struct Device {
    id: usize,
    name: String,
    hardware: Hardware,
}

struct Subscription {
    seat: seat::ZwpTabletSeatV2,
    display: DisplayHandle,
    tools: Vec<(usize, Tool)>,
    pads: Vec<(usize, Pad)>,
}

impl Subscription {
    fn announce(&mut self, device: &Device) {
        let Some(client) = self.seat.client() else {
            return;
        };

        match device.hardware {
            Hardware::Pen { pressure } => {
                if let Some(tool) =
                    Tool::announce(&self.seat, &client, &self.display, &device.name, pressure)
                {
                    self.tools.push((device.id, tool));
                }
            }
            Hardware::Pad(axes) => {
                if let Some(pad) = Pad::announce(&self.seat, &client, &self.display, axes) {
                    self.pads.push((device.id, pad));
                }
            }
        }
    }
}

/// One subscription per tablet seat resource.
#[derive(Default)]
pub(crate) struct Tablets {
    devices: Vec<Device>,
    subscriptions: Vec<Subscription>,
    active: Option<usize>,
}

impl Tablets {
    fn subscribe(&mut self, seat: seat::ZwpTabletSeatV2, display: DisplayHandle) {
        let mut subscription = Subscription {
            seat,
            display,
            tools: Vec::new(),
            pads: Vec::new(),
        };

        for device in &self.devices {
            subscription.announce(device);
        }

        self.subscriptions.push(subscription);
    }

    pub fn add(&mut self, id: usize, name: &str, hardware: Hardware) {
        let device = Device {
            id,
            name: name.to_owned(),
            hardware,
        };

        for subscription in &mut self.subscriptions {
            subscription.announce(&device);
        }

        self.devices.push(device);
    }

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

    pub fn pad_button(&mut self, device: usize, time: u32, button: u32, down: bool) {
        for subscription in &self.subscriptions {
            // perf-ok: small bounded `pads`; linear scan beats building an index
            if let Some((_, pad)) = subscription.pads.iter().find(|(id, _)| *id == device) {
                pad.button(time, button, down);
            }
        }
    }

    pub fn pad_motion(&mut self, device: usize, time: u32, motion: PadMotion) {
        for subscription in &mut self.subscriptions {
            if let Some((_, pad)) = subscription.pads.iter_mut().find(|(id, _)| *id == device) {
                pad.motion(time, motion);
            }
        }
    }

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

impl State {
    pub(crate) fn tablet_frame(
        &mut self,
        device: usize,
        time: u32,
        output: usize,
        frame: TabletFrame,
    ) {
        let Some(rect) = self.outputs.get(output).map(|output| output.canvas) else {
            return;
        };
        let point = (
            f64::from(rect.x) + frame.x * f64::from(rect.w - 1),
            f64::from(rect.y) + frame.y * f64::from(rect.h - 1),
        );
        let target = frame
            .tool
            .is_some()
            .then(|| self.input_target(point).map(|surface| surface.obj.clone()))
            .flatten();
        self.serial = self.serial.wrapping_add(1);
        let serial = self.serial;

        if frame.tool.is_some() {
            self.seat.handlers.tablets.active = Some(device);
        } else if self.seat.handlers.tablets.active == Some(device) {
            self.seat.handlers.tablets.active = None;
        }

        for subscription in &mut self.seat.handlers.tablets.subscriptions {
            let Some((_, tool)) = subscription.tools.iter_mut().find(|(id, _)| *id == device)
            else {
                continue;
            };

            if let Some(kind) = frame.tool
                && !tool.select(
                    kind,
                    &subscription.seat,
                    &subscription.display,
                    serial,
                    time,
                )
            {
                continue;
            }

            let focus = tool
                .grab()
                .or(target.as_ref())
                .filter(|surface| tool.owns(surface));
            let place = frame
                .tool
                .is_some()
                .then(|| {
                    // perf-ok: one lookup per tablet subscription (a handful of clients).
                    let surface = self
                        .surfaces
                        .iter()
                        .find(|s| Some(&s.obj) == focus && s.rect.is_some())?;
                    let rect = surface.buffer_rect();

                    Some((
                        surface.obj.clone(),
                        surface.scale.local_point(point, (rect.x, rect.y)),
                    ))
                })
                .flatten();
            tool.update(serial, time, frame, place);

            if self.seat.handlers.tablets.active.is_none()
                || self.seat.handlers.tablets.active == Some(device)
            {
                for (_, pad) in &mut subscription.pads {
                    pad.focus(serial, time, &tool.tablet, tool.focus.as_ref());
                }
            }
        }
    }
}
