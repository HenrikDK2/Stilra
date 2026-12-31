//! Clipboard side of the in-process client: copy text, see the offered selection, paste it.

use std::{
    io::Write,
    os::{fd::AsFd, unix::net::UnixStream},
};
use stilra_wlclient::noop_core;

use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::WlDataDeviceManager,
        wl_data_offer::WlDataOffer,
        wl_data_source::{self, WlDataSource},
        wl_seat::WlSeat,
    },
};

use super::client::{Client, Handlers};

const TEXT: &str = "text/plain;charset=utf-8";

#[derive(Default)]
pub struct Clipboard {
    pub(super) manager: Option<WlDataDeviceManager>,
    pub(super) seat: Option<WlSeat>,
    device: Option<WlDataDevice>,
    source: Option<WlDataSource>,
    text: Vec<u8>,
    offer: Option<WlDataOffer>,
}

impl Clipboard {
    /// Creates the data device once the manager and the seat are bound.
    pub(super) fn bound(&mut self, qh: &QueueHandle<Handlers>) {
        if self.device.is_none()
            && let (Some(manager), Some(seat)) = (&self.manager, &self.seat)
        {
            self.device = Some(manager.get_data_device(seat, qh, ()));
        }
    }
}

impl Client {
    /// Makes `text` the clipboard selection (plain UTF-8 text).
    pub fn copy(&mut self, text: &str) {
        let qh = self.queue.handle();
        let clipboard = &mut self.handlers.clipboard;
        let (Some(manager), Some(device)) = (&clipboard.manager, &clipboard.device) else {
            panic!("the compositor offers no data device");
        };

        let source = manager.create_data_source(&qh, ());
        source.offer(TEXT.into());
        device.set_selection(Some(&source), 0);
        clipboard.text = text.as_bytes().to_vec();
        clipboard.source = Some(source);
    }

    /// Whether the compositor currently offers a selection to this client.
    pub fn has_selection(&mut self) -> bool {
        self.handlers.clipboard.offer.is_some()
    }

    /// Asks the selection owner for its text; read the returned stream until EOF while the
    /// compositor is served. `None` without an offer.
    pub fn paste(&mut self) -> Option<UnixStream> {
        let offer = self.handlers.clipboard.offer.clone()?;
        let (reader, writer) = UnixStream::pair().expect("socket pair");
        reader.set_nonblocking(true).expect("nonblocking");
        offer.receive(TEXT.into(), writer.as_fd());
        drop(writer);

        Some(reader)
    }
}

impl Dispatch<WlDataDevice, ()> for Handlers {
    fn event(
        state: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_device::Event::Selection { id } = event {
            state.clipboard.offer = id;
        }
    }

    wayland_client::event_created_child!(
        Handlers,
        WlDataDevice,
        [0 => (WlDataOffer, ())]
    );
}

impl Dispatch<WlDataSource, ()> for Handlers {
    fn event(
        state: &mut Self,
        _: &WlDataSource,
        event: wl_data_source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_source::Event::Send { fd, .. } = event {
            // The compositor on this thread reads a long text only after this returns.
            let text = state.clipboard.text.clone();
            std::thread::spawn(move || {
                if let Err(error) = std::fs::File::from(fd).write_all(&text) {
                    stilra_log::warn!("testing", "clipboard paste write failed: {error}");
                }
            });
        }
    }
}

noop_core!(Handlers: WlDataOffer, WlDataDeviceManager, WlSeat);
