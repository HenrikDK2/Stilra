use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1::{self as device, ZwlrDataControlDeviceV1 as Device},
    zwlr_data_control_manager_v1 as manager,
    zwlr_data_control_offer_v1::ZwlrDataControlOfferV1 as Offer,
    zwlr_data_control_source_v1::{self as source, ZwlrDataControlSourceV1 as Source},
};

pub(super) type Manager = manager::ZwlrDataControlManagerV1;

use super::{Connection, Copy, Dispatch, QueueHandle, delegate_noop, paste, wl_seat};

pub(super) fn set(
    manager: &Manager,
    seat: &wl_seat::WlSeat,
    queue: &QueueHandle<Copy>,
    mime: &str,
) {
    let device = manager.get_data_device(seat, queue, ());
    let source = manager.create_data_source(queue, ());
    source.offer(mime.to_owned());
    device.set_selection(Some(&source));
}

delegate_noop!(Copy: ignore Manager);
delegate_noop!(Copy: ignore Offer);

impl Dispatch<Device, ()> for Copy {
    fn event(
        _: &mut Self,
        _: &Device,
        _: device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }

    wayland_client::event_created_child!(Copy, Device, [
        device::EVT_DATA_OFFER_OPCODE => (Offer, ()),
    ]);
}

impl Dispatch<Source, ()> for Copy {
    fn event(
        state: &mut Self,
        _: &Source,
        event: source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            source::Event::Send { fd, .. } => paste(fd, &state.data),
            source::Event::Cancelled => state.cancelled = true,
            _ => {}
        }
    }
}
