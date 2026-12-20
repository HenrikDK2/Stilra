//! Putting data on the clipboard through wlr or ext data control, without a surface or focus.
use std::{
    io,
    os::fd::{AsFd, OwnedFd},
    sync::Arc,
};

use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry, wl_seat},
};

use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::ExtDataControlOfferV1,
    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
};

use crate::{ClientWait, Error, Poll, Source, Wake, data_transfer::Transfers};

mod wlr;

const TRANSFERS: u64 = 0;

/// Makes `data` the clipboard selection as `mime` and answers every paste with it.
///
/// Blocks until another client replaces the selection, so run it on its own thread.
/// Fails when the compositor lacks a data-control manager or the connection breaks.
///
/// ```no_run
/// use stilra_wlclient::clipboard;
///
/// std::thread::spawn(|| clipboard::copy("text/plain", b"hello"));
/// ```
pub fn copy(mime: &str, data: &[u8]) -> Result<(), Error> {
    offer(mime, data, || {})
}

/// Keep serving a selection, calling `ready` once the compositor processed the offer.
///
/// ```no_run
/// stilra_wlclient::clipboard::offer("text/plain", b"hello", || println!("copied"))?;
/// # Ok::<(), stilra_wlclient::Error>(())
/// ```
pub fn offer(mime: &str, data: &[u8], ready: impl FnOnce()) -> Result<(), Error> {
    offer_owned(mime, data.to_vec(), ready)
}

/// Serve an owned selection, sharing its payload across concurrent transfers.
///
/// ```no_run
/// stilra_wlclient::clipboard::offer_owned("text/plain", b"hello".to_vec(), || {})?;
/// # Ok::<(), stilra_wlclient::Error>(())
/// ```
pub fn offer_owned(mime: &str, data: Vec<u8>, ready: impl FnOnce()) -> Result<(), Error> {
    offer_owned_if(mime, data, || Ok(()), ready)
}

/// Check a cancellation gate after connecting and before publishing the selection.
pub fn offer_owned_if(
    mime: &str,
    data: Vec<u8>,
    publish: impl FnOnce() -> io::Result<()>,
    ready: impl FnOnce(),
) -> Result<(), Error> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Copy>(&connection)?;
    let handle = &queue.handle();

    let seat: wl_seat::WlSeat = globals
        .bind(handle, 1..=1, ())
        .map_err(|_| Error::MissingGlobal("wl_seat"))?;
    publish()?;
    if let Ok(manager) = globals.bind::<wlr::Manager, _, _>(handle, 1..=2, ()) {
        wlr::set(&manager, &seat, handle, mime);
    } else {
        let manager: ExtDataControlManagerV1 = globals
            .bind(handle, 1..=1, ())
            .map_err(|_| Error::MissingGlobal("ext_data_control_manager_v1"))?;
        let device = manager.get_data_device(&seat, handle, ());
        let source = manager.create_data_source(handle, ());
        source.offer(mime.to_owned());
        device.set_selection(Some(&source));
    }

    let mut state = Copy::new(data)?;

    queue.roundtrip(&mut state)?;

    if !state.cancelled {
        ready();
    }

    state.serve(Source::from_queue(connection, queue))
}

struct Copy {
    data: Arc<[u8]>,
    transfers: Transfers<()>,
    cancelled: bool,
}

impl Copy {
    fn new(data: Vec<u8>) -> io::Result<Self> {
        Ok(Self {
            data: data.into(),
            transfers: Transfers::new(0)?,
            cancelled: false,
        })
    }

    fn paste(&mut self, fd: OwnedFd) {
        if !self.cancelled
            && let Err(error) = self.transfers.send(fd, self.data.clone())
        {
            stilra_log::warn!("app", "clipboard send: {error}");
        }
    }

    fn serve(mut self, source: Source<Self>) -> Result<(), Error> {
        let poll = Poll::new()?;
        poll.watch(self.transfers.readiness().as_fd(), TRANSFERS)?;
        let mut wait = ClientWait::new(source, poll)?;

        while !self.cancelled {
            wait.dispatch_pending(&mut self)?;
            if self.cancelled {
                break;
            }

            match wait.next(None, false)? {
                Wake::External(TRANSFERS) => {
                    self.transfers.ready()?;
                }
                Wake::Disconnected(error) => return Err(error),
                _ => {}
            }
        }

        // The compositor no longer owns this selection. Existing pipes still belong to
        // readers who requested it earlier. Their original transfer deadlines remain armed.
        drop(wait);
        let transfers = self.transfers.readiness();
        while self.transfers.pending() {
            transfers.wait()?;
            self.transfers.ready()?;
        }
        Ok(())
    }
}

delegate_noop!(Copy: ignore wl_seat::WlSeat);
delegate_noop!(Copy: ignore ExtDataControlManagerV1);
delegate_noop!(Copy: ignore ExtDataControlOfferV1);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Copy {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for Copy {
    fn event(
        _: &mut Self,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_device_v1::Event::DataOffer { id } = event {
            id.destroy();
        }
    }

    wayland_client::event_created_child!(Copy, ExtDataControlDeviceV1, [
        ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ()),
    ]);
}

impl Dispatch<ExtDataControlSourceV1, ()> for Copy {
    fn event(
        state: &mut Self,
        _: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_source_v1::Event::Send { fd, .. } => state.paste(fd),
            ext_data_control_source_v1::Event::Cancelled => state.cancelled = true,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
