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
    Runtime,
    ui::{TextEdit, TextStorage},
    wl::KeyEvent,
};

use super::{ClipboardCommand, TextMime};

/// Plain-text selection for a client with a Wayland seat.
///
/// ```ignore
/// let clipboard = Clipboard::bind(&globals, &queue, &seat)?;
/// ```
pub struct Clipboard {
    manager: WlDataDeviceManager,
    device: WlDataDevice,
    selection: Option<WlDataOffer>,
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
            transfer: Transfers::new(1024 * 1024)?,
        })
    }

    pub fn readiness(&self) -> Arc<stilra_wlclient::Poll> {
        self.transfer.readiness()
    }

    pub fn receive(&mut self) -> io::Result<Option<Paste>> {
        Ok(self
            .transfer
            .ready()?
            .and_then(|(token, data)| data.ok().map(|bytes| Paste::new(token, bytes))))
    }

    pub fn watch<D: ClipboardClient + 'static>(
        &self,
        runtime: &mut Runtime<'_, D>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        runtime.on_readable(self.readiness(), |model: &mut D, _| {
            while let Some(clipboard) = model.text_clipboard() {
                let Some(paste) = clipboard.receive()? else {
                    break;
                };

                model.text_paste(paste);
            }

            Ok(true)
        })?;
        Ok(())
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
                let selected = edit.selected_text();

                if export && !selected.is_empty() {
                    let source = self
                        .manager
                        .create_data_source(queue, Arc::from(selected.as_bytes()));

                    for mime in TextMime::ALL {
                        source.offer(mime.name().into());
                    }

                    self.device.set_selection(Some(&source), serial);
                }

                if command == ClipboardCommand::Cut && !edit.selection().is_empty() {
                    edit.replace("");
                    edit.restart_caret(stilra_wlclient::monotonic_ns());
                }
            }
            ClipboardCommand::Paste => {
                if let Some((offer, mime)) = self.selection.as_ref().and_then(|offer| {
                    let kind = *offer.data::<Mutex<Option<TextMime>>>()?.lock().ok()?;
                    Some((offer, kind?.name()))
                }) && let Ok(fd) = self.transfer.receive(edit.begin_paste())
                {
                    offer.receive(mime.into(), fd.as_fd());
                }
            }
        }

        true
    }
}

/// Completed clipboard receive. Bytes are erased when released.
///
/// ```ignore
/// paste.apply(&mut edit);
/// ```
pub struct Paste {
    token: u64,
    bytes: Vec<u8>,
}

impl Paste {
    /// Wrap bytes read for the token returned by `TextEdit::begin_paste`.
    pub fn new(token: u64, bytes: Vec<u8>) -> Self {
        Self { token, bytes }
    }

    pub fn apply(&self, edit: &mut TextEdit<impl TextStorage>) -> bool {
        self.apply_if(edit, |_| true, usize::MAX)
    }

    pub fn apply_if(
        &self,
        edit: &mut TextEdit<impl TextStorage>,
        allows: impl FnOnce(&str) -> bool,
        capacity: usize,
    ) -> bool {
        let Ok(text) = std::str::from_utf8(&self.bytes) else {
            return false;
        };

        let retained = edit.value().len() - edit.selection().len();

        if text.len() > capacity.saturating_sub(retained)
            || !allows(text)
            || !edit.finish_paste_text(self.token, text)
        {
            return false;
        }

        edit.restart_caret(stilra_wlclient::monotonic_ns());
        true
    }
}

impl Drop for Paste {
    fn drop(&mut self) {
        stilra_sys::secret::erase(&mut self.bytes);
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
            let mut mime = mime.lock().unwrap();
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
                if let Some(clipboard) = model.text_clipboard() {
                    let _ = clipboard.transfer.send(fd, bytes.clone());
                }
            }

            wl_data_source::Event::Cancelled => source.destroy(),
            _ => {}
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
