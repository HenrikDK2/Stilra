//! Primary selection side of the flow client. Key `p` makes the client the primary selection
//! owner (text `primary text`). Prints `primary` whenever a primary offer arrives. Mode
//! `paste-primary` reads that offer after Escape and prints `pasted primary <text>`.
use super::*;
use stilra_wlclient::noop_core;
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
        &mut self,
        queue: &mut wayland_client::EventQueue<Self>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let offer = self.primary.offer.as_ref().ok_or("no primary offer")?;
        offer.receive(
            "text/plain".into(),
            self.transfers.receive(selection::Target::Primary)?.as_fd(),
        );
        self.drive_selection(queue)
    }
}

noop_core!(Client: manager::ZwpPrimarySelectionDeviceManagerV1, offer::ZwpPrimarySelectionOfferV1);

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
            if let Some(old) = client.primary.offer.take() {
                old.destroy();
            }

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
        client: &mut Self,
        _: &source::ZwpPrimarySelectionSourceV1,
        event: source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let source::Event::Send { fd, .. } = event {
            client
                .transfers
                .send(fd, b"primary text")
                .expect("write primary paste");
        }
    }
}

#[cfg(test)]
impl PrimarySide {
    pub(super) fn inert(connection: &Connection) -> Self {
        use wayland_client::Proxy;
        let backend = connection.backend().downgrade();
        Self {
            device: device::ZwpPrimarySelectionDeviceV1::inert(backend.clone()),
            source: source::ZwpPrimarySelectionSourceV1::inert(backend),
            offer: None,
        }
    }
}
