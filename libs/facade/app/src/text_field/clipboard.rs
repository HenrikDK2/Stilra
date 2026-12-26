mod export;
#[cfg(test)]
mod tests;

mod paste;
pub use paste::Paste;
mod runtime;
pub use export::{CopyStatus, offer_text};

use std::{
    io,
    os::fd::AsFd,
    sync::{Arc, Mutex},
};

use stilra_wlclient::{
    Globals,
    data_transfer::Transfers,
    wayland_client::{
        Connection, Dispatch, Proxy, QueueHandle, event_created_child,
        protocol::{
            wl_data_device::{self, WlDataDevice},
            wl_data_device_manager::WlDataDeviceManager,
            wl_data_offer::{self, WlDataOffer},
            wl_data_source::{self, WlDataSource},
            wl_seat::WlSeat,
        },
    },
};

use crate::{
    ui::{TextEdit, TextStorage},
    wl::KeyEvent,
};

use super::{ClipboardCommand, TextMime};

fn export_selection(
    edit: &mut TextEdit<impl TextStorage>,
    command: ClipboardCommand,
    export: bool,
    copy: impl FnOnce(&str) -> bool,
) {
    if export
        && !edit.selection().is_empty()
        && copy(edit.selected_text())
        && command == ClipboardCommand::Cut
    {
        edit.replace("");
        edit.restart_caret(stilra_wlclient::monotonic_ns());
    }
}

/// Plain-text selection for a client with a Wayland seat.
///
/// ```ignore
/// let clipboard = Clipboard::bind(&globals, &queue, &seat)?;
/// ```
pub struct Clipboard {
    manager: WlDataDeviceManager,
    device: WlDataDevice,
    selection: Option<WlDataOffer>,
    source: Option<WlDataSource>,
    transfer: Transfers<u64>,
}

/// Dispatch and receive clipboard events on the client's existing Wayland loop.
///
/// ```ignore
/// stilra_app::delegate_text_clipboard!(App);
/// ```
pub trait ClipboardClient {
    fn text_clipboard(&mut self) -> Option<&mut Clipboard>;
    fn text_paste(&mut self, paste: Paste);
}

impl Clipboard {
    pub fn for_seat<D>(
        globals: &Globals,
        queue: &QueueHandle<D>,
        seat: &stilra_wlclient::Seat<impl Copy>,
    ) -> io::Result<Option<Self>>
    where
        D: Dispatch<WlDataDeviceManager, ()> + Dispatch<WlDataDevice, ()> + 'static,
    {
        seat.wl_seat()
            .map(|seat| Self::bind(globals, queue, seat))
            .transpose()
            .map(Option::flatten)
    }

    pub fn bind<D>(
        globals: &Globals,
        queue: &QueueHandle<D>,
        seat: &WlSeat,
    ) -> io::Result<Option<Self>>
    where
        D: Dispatch<WlDataDeviceManager, ()> + Dispatch<WlDataDevice, ()> + 'static,
    {
        let Ok(manager) = globals.bind_range::<WlDataDeviceManager, _>(queue, 1..=3) else {
            return Ok(None);
        };

        Self::from_manager(manager, seat, queue).map(Some)
    }

    pub fn from_manager<D>(
        manager: WlDataDeviceManager,
        seat: &WlSeat,
        queue: &QueueHandle<D>,
    ) -> io::Result<Self>
    where
        D: Dispatch<WlDataDevice, ()> + 'static,
    {
        Ok(Self {
            device: manager.get_data_device(seat, queue, ()),
            manager,
            selection: None,
            source: None,
            transfer: Transfers::new(1024 * 1024)?,
        })
    }

    pub fn readiness(&self) -> Arc<stilra_wlclient::Poll> {
        self.transfer.readiness()
    }

    pub fn receive(&mut self) -> io::Result<Option<Paste>> {
        while let Some((token, data)) = self.transfer.ready()? {
            match data {
                Ok(bytes) => return Ok(Some(Paste::new(token, bytes))),
                Err(error) => stilra_log::warn!("app", "clipboard transfer: {error}"),
            }
        }
        Ok(None)
    }

    /// Handle clipboard shortcuts. Masked fields pass `false` for `export`.
    pub fn key<D: Dispatch<WlDataSource, Arc<[u8]>> + 'static>(
        &mut self,
        queue: &QueueHandle<D>,
        serial: u32,
        edit: &mut TextEdit<impl TextStorage>,
        event: KeyEvent,
        export: bool,
    ) -> bool {
        self.key_parts(queue, serial, edit, (event.sym, event.mods), export)
    }

    pub fn key_parts<D: Dispatch<WlDataSource, Arc<[u8]>> + 'static>(
        &mut self,
        queue: &QueueHandle<D>,
        serial: u32,
        edit: &mut TextEdit<impl TextStorage>,
        (sym, mods): (u32, crate::wl::KeyMods),
        export: bool,
    ) -> bool {
        let Some(command) = ClipboardCommand::for_key(sym, mods) else {
            return false;
        };

        match command {
            ClipboardCommand::Copy | ClipboardCommand::Cut => {
                export_selection(edit, command, export, |value| {
                    self.copy(queue, serial, value)
                });
            }
            ClipboardCommand::Paste => {
                if let Some((offer, mime)) = self.selection.as_ref().and_then(|offer| {
                    let kind = *offer
                        .data::<Mutex<Option<TextMime>>>()?
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    Some((offer, kind?.name()))
                }) {
                    match self.transfer.receive(edit.begin_paste()) {
                        Ok(fd) => offer.receive(mime.into(), fd.as_fd()),
                        Err(error) => stilra_log::warn!("app", "clipboard receive: {error}"),
                    }
                }
            }
        }

        true
    }
}

impl<D: Dispatch<WlDataDeviceManager, ()> + 'static> Dispatch<WlDataDeviceManager, (), D>
    for Clipboard
{
    fn event(
        _: &mut D,
        _: &WlDataDeviceManager,
        _: <WlDataDeviceManager as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
    }
}

impl<D> Dispatch<WlDataDevice, (), D> for Clipboard
where
    D: ClipboardClient
        + Dispatch<WlDataDevice, ()>
        + Dispatch<WlDataOffer, Mutex<Option<TextMime>>>
        + 'static,
{
    event_created_child!(D, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, Mutex::<Option<TextMime>>::default())
    ]);

    fn event(
        model: &mut D,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        let Some(clipboard) = model.text_clipboard() else {
            return;
        };

        match event {
            wl_data_device::Event::Selection { id } => {
                if let Some(old) = std::mem::replace(&mut clipboard.selection, id) {
                    old.destroy();
                }
            }
            wl_data_device::Event::Enter {
                id: Some(offer), ..
            } => offer.destroy(),
            _ => {}
        }
    }
}

impl<D: Dispatch<WlDataOffer, Mutex<Option<TextMime>>> + 'static>
    Dispatch<WlDataOffer, Mutex<Option<TextMime>>, D> for Clipboard
{
    fn event(
        _: &mut D,
        _: &WlDataOffer,
        event: wl_data_offer::Event,
        mime: &Mutex<Option<TextMime>>,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        if let wl_data_offer::Event::Offer { mime_type } = event
            && let Some(offered) = TextMime::parse(&mime_type)
        {
            let mut mime = mime
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *mime = (*mime).max(Some(offered));
        }
    }
}

impl<D: ClipboardClient + Dispatch<WlDataSource, Arc<[u8]>> + 'static>
    Dispatch<WlDataSource, Arc<[u8]>, D> for Clipboard
{
    fn event(
        model: &mut D,
        source: &WlDataSource,
        event: wl_data_source::Event,
        bytes: &Arc<[u8]>,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        match event {
            wl_data_source::Event::Send { mime_type, fd }
                if TextMime::parse(&mime_type).is_some() =>
            {
                if let Some(clipboard) = model.text_clipboard()
                    && let Err(error) = clipboard.transfer.send(fd, bytes.clone())
                {
                    stilra_log::warn!("app", "clipboard send: {error}");
                }
            }

            wl_data_source::Event::Cancelled => {
                if let Some(clipboard) = model.text_clipboard()
                    && clipboard.source.as_ref() == Some(source)
                {
                    clipboard.source = None;
                }
                source.destroy();
            }
            _ => {}
        }
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        if let Some(offer) = self.selection.take() {
            offer.destroy();
        }
        if let Some(source) = self.source.take() {
            source.destroy();
        }
        if self.device.version() >= wl_data_device::REQ_RELEASE_SINCE {
            self.device.release();
        }
    }
}

/// Delegate a Wayland client's plain-text selection protocol events.
#[macro_export]
macro_rules! delegate_text_clipboard {
    ($model:ty) => {
        $crate::wl::wayland_client::delegate_dispatch!($model: [
            $crate::wl::wayland_client::protocol::wl_data_device_manager::WlDataDeviceManager: ()
        ] => $crate::text_field::Clipboard);
        $crate::wl::wayland_client::delegate_dispatch!($model: [
            $crate::wl::wayland_client::protocol::wl_data_device::WlDataDevice: ()
        ] => $crate::text_field::Clipboard);
        $crate::wl::wayland_client::delegate_dispatch!($model: [
            $crate::wl::wayland_client::protocol::wl_data_offer::WlDataOffer:
                std::sync::Mutex<Option<$crate::text_field::TextMime>>
        ] => $crate::text_field::Clipboard);
        $crate::wl::wayland_client::delegate_dispatch!($model: [
            $crate::wl::wayland_client::protocol::wl_data_source::WlDataSource: std::sync::Arc<[u8]>
        ] => $crate::text_field::Clipboard);
    };
}
