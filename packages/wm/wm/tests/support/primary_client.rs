//! Primary selection side of the flow client. Key `p` makes the client the primary selection
//! owner (text `primary text`). Prints `primary` whenever a primary offer arrives. Mode
//! `paste-primary` reads that offer after Escape and prints `pasted primary <text>`.
use super::*;
use wayland_protocols::wp::primary_selection::zv1::client::{
    zwp_primary_selection_device_manager_v1 as manager, zwp_primary_selection_device_v1 as device,
    zwp_primary_selection_offer_v1 as offer, zwp_primary_selection_source_v1 as source,
};

pub(super) struct PrimarySide {
    pub(super) device: device::ZwpPrimarySelectionDeviceV1,
    pub(super) source: source::ZwpPrimarySelectionSourceV1,
    offer: Option<offer::ZwpPrimarySelectionOfferV1>,
}

impl PrimarySide {
    pub(super) fn bind(
        globals: &wayland_client::globals::GlobalList,
        handle: &QueueHandle<Client>,
        seat: &wl_seat::WlSeat,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let manager =
            globals.bind::<manager::ZwpPrimarySelectionDeviceManagerV1, _, _>(handle, 1..=1, ())?;
        let source = manager.create_source(handle, ());
        source.offer("text/plain".into());

        Ok(Self {
            device: manager.get_device(seat, handle, ()),
            source,
            offer: None,
        })
    }
}

impl Client {
    /// Key `p` (evdev 25) takes the primary selection.
    pub(super) fn primary_key(&self, key: u32, serial: u32) {
        if key == 25 {
            self.primary
                .device
                .set_selection(Some(&self.primary.source), serial);
        }
    }

    pub(super) fn paste_primary(
        &self,
        connection: &Connection,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let offer = self.primary.offer.as_ref().ok_or("no primary offer")?;
        let (mut input, output) = std::os::unix::net::UnixStream::pair()?;
        offer.receive("text/plain".into(), output.as_fd());
        connection.flush()?;
        drop(output);

        let mut text = String::new();
        input.read_to_string(&mut text)?;
        eprintln!("pasted primary {text}");

        Ok(())
    }
}

delegate_noop!(Client: ignore manager::ZwpPrimarySelectionDeviceManagerV1);
delegate_noop!(Client: ignore offer::ZwpPrimarySelectionOfferV1);

impl Dispatch<device::ZwpPrimarySelectionDeviceV1, ()> for Client {
    fn event(
        client: &mut Self,
        _: &device::ZwpPrimarySelectionDeviceV1,
        event: device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let device::Event::Selection { id } = event {
            client.primary.offer = id;

            if client.primary.offer.is_some() {
                eprintln!("primary");
            }
        }
    }

    wayland_client::event_created_child!(Client, device::ZwpPrimarySelectionDeviceV1, [
        device::EVT_DATA_OFFER_OPCODE => (offer::ZwpPrimarySelectionOfferV1, ()),
    ]);
}

impl Dispatch<source::ZwpPrimarySelectionSourceV1, ()> for Client {
    fn event(
        _: &mut Self,
        _: &source::ZwpPrimarySelectionSourceV1,
        event: source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let source::Event::Send { fd, .. } = event {
            std::fs::File::from(fd)
                .write_all(b"primary text")
                .expect("write primary paste");
        }
    }
}
