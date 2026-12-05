//! Putting data on the clipboard through `ext_data_control_v1`, without a surface or focus.
use std::{fs::File, io::Write, os::fd::OwnedFd};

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

use crate::Error;

/// Makes `data` the clipboard selection as `mime` and answers every paste with it.
///
/// Blocks until another client replaces the selection, so run it on its own thread.
/// Fails when the compositor lacks `ext_data_control_manager_v1` or the connection breaks.
///
/// ```no_run
/// use stilra_wlclient::clipboard;
///
/// std::thread::spawn(|| clipboard::copy("text/plain", b"hello"));
/// ```
pub fn copy(mime: &str, data: &[u8]) -> Result<(), Error> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Copy>(&connection)?;
    let handle = &queue.handle();

    let seat: wl_seat::WlSeat = globals
        .bind(handle, 1..=1, ())
        .map_err(|_| Error::MissingGlobal("wl_seat"))?;
    let manager: ExtDataControlManagerV1 = globals
        .bind(handle, 1..=1, ())
        .map_err(|_| Error::MissingGlobal("ext_data_control_manager_v1"))?;

    let device = manager.get_data_device(&seat, handle, ());
    let source = manager.create_data_source(handle, ());
    source.offer(mime.to_owned());
    device.set_selection(Some(&source));

    let mut state = Copy {
        data: data.to_vec(),
        cancelled: false,
    };

    while !state.cancelled {
        queue.blocking_dispatch(&mut state)?;
    }

    Ok(())
}

struct Copy {
    data: Vec<u8>,
    cancelled: bool,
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
        _: ext_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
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
            ext_data_control_source_v1::Event::Send { fd, .. } => paste(fd, &state.data),
            ext_data_control_source_v1::Event::Cancelled => state.cancelled = true,
            _ => {}
        }
    }
}

/// Writes `data` to the pasting client; a reader that went away is not an error.
fn paste(fd: OwnedFd, data: &[u8]) {
    let _ = File::from(fd).write_all(data);
}
