//! Tablet seat subscriptions and device registration.

use crate::input::pointer::hit::PointerHitState as _;
use crate::user_data::Data;
mod pad;
mod tool;

use crate::handlers::*;
use stilra_input::tablet::TabletFrame;
use wayland_protocols::wp::tablet::zv2::server::{
    zwp_tablet_manager_v2 as manager, zwp_tablet_pad_group_v2 as group,
    zwp_tablet_pad_ring_v2 as ring, zwp_tablet_pad_strip_v2 as strip, zwp_tablet_pad_v2 as pad_v2,
    zwp_tablet_seat_v2 as seat, zwp_tablet_tool_v2 as tool_v2, zwp_tablet_v2 as tablet,
};
use wm_seat_model::tablet::{Device, Subscription};
pub(crate) use wm_seat_model::tablet::{Hardware, Tablets};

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
            let seat = init.init(tablet_seat, Data(()));
            subscribe(&mut state.seat.handlers.tablets, seat, display.clone());
        }
    }
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::ZwpTabletManagerV2, _>(1, Data(()));
}

fn subscribe(tablets: &mut Tablets, seat: seat::ZwpTabletSeatV2, display: DisplayHandle) {
    let mut subscription = Subscription {
        seat,
        display,
        tools: Vec::new(),
        pads: Vec::new(),
    };

    for device in &tablets.devices {
        announce(&mut subscription, device);
    }

    tablets.subscriptions.push(subscription);
}

pub(crate) fn add(tablets: &mut Tablets, id: usize, name: &str, hardware: Hardware) {
    let device = Device {
        id,
        name: name.to_owned(),
        hardware,
    };

    for subscription in &mut tablets.subscriptions {
        announce(subscription, &device);
    }

    tablets.devices.push(device);
}

fn announce(subscription: &mut Subscription, device: &Device) {
    let Some(client) = subscription.seat.client() else {
        return;
    };

    match device.hardware {
        Hardware::Pen { pressure } => {
            if let Some(tool) = tool::announce(
                &subscription.seat,
                &client,
                &subscription.display,
                &device.name,
                pressure,
            ) {
                subscription.tools.push((device.id, tool));
            }
        }
        Hardware::Pad(axes) => {
            if let Some(pad) =
                pad::announce(&subscription.seat, &client, &subscription.display, axes)
            {
                subscription.pads.push((device.id, pad));
            }
        }
    }
}

/// Behaviour of [`State`] for this module.
pub(crate) trait SeatTabletState: Sized {
    fn tablet_frame(&mut self, device: usize, time: u32, output: usize, frame: TabletFrame);
}

impl SeatTabletState for State {
    fn tablet_frame(&mut self, device: usize, time: u32, output: usize, frame: TabletFrame) {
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
                    serial,
                    time,
                    |client, kind, pressure| {
                        let (seat, display) = (&subscription.seat, &subscription.display);
                        tool::announce_kind(seat, client, display, kind, pressure)
                    },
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
