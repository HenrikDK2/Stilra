mod drag;
mod events;
mod scroll;
mod target;
mod text;

use std::{io, os::fd::AsFd, path::PathBuf, sync::Arc};

use files_ops::fileops::{
    Kind,
    clipboard::{CutToken, Request, Selection},
};

use stilra_app::wl::{
    Globals, Seat,
    data_transfer::Transfers,
    wayland_client::{
        Proxy, QueueHandle,
        protocol::{
            wl_data_device::WlDataDevice,
            wl_data_device_manager::{DndAction, WlDataDeviceManager},
            wl_data_offer::WlDataOffer,
            wl_data_source::WlDataSource,
        },
    },
};

use stilra_app::{DragIcon, Runtime, ui::Rect};

use stilra_os::file_uri::{decode_list, encode_list};

use super::App;

const URI_LIST: &str = "text/uri-list";
const GNOME_FILES: &str = "x-special/gnome-copied-files";
const ACTIONS: DndAction = DndAction::Copy.union(DndAction::Move);

enum Payload {
    Files { uris: Arc<[u8]>, gnome: Arc<[u8]> },
    Text(Arc<[u8]>),
}

enum Incoming {
    Text(u64),
    Paste {
        ticket: u64,
        folder: PathBuf,
        gnome: bool,
        token: Option<CutToken>,
        owner: Option<WlDataSource>,
    },
    Drop {
        folder: PathBuf,
        kind: Kind,
        offer: WlDataOffer,
    },
}

struct Hover {
    offer: WlDataOffer,
    serial: u32,
    at: (i32, i32),
    accepted: Option<bool>,
    actions: Option<(DndAction, DndAction)>,
    target: Option<target::Target>,
    scroll_due: Option<u64>,
}

struct Press {
    at: (i32, i32),
    serial: u32,
    entry: files_core::EntryId,
    generation: u64,
    click_on_release: bool,
}

pub(in crate::app) struct WaylandClipboard {
    manager: WlDataDeviceManager,
    device: WlDataDevice,
    transfers: Transfers<Incoming>,
    selection: Option<WlDataOffer>,
    publishing: bool,
    owner: Option<WlDataSource>,
    cut: bool,
    press: Option<Press>,
    drag: Option<drag::ActiveDrag>,
    hover: Option<Hover>,
}

impl WaylandClipboard {
    pub(in crate::app) fn bind(
        globals: &Globals,
        queue: &QueueHandle<App>,
        seat: &Seat<crate::app::window::Role>,
    ) -> io::Result<Option<Self>> {
        let Ok(manager) = globals.bind_range::<WlDataDeviceManager, _>(queue, 3..=3) else {
            return Ok(None);
        };

        let Some(seat) = seat.wl_seat() else {
            return Ok(None);
        };

        let device = manager.get_data_device(seat, queue, ());

        Ok(Some(Self {
            manager,
            device,
            transfers: Transfers::new(16 * 1024 * 1024)?,
            selection: None,
            publishing: false,
            owner: None,
            cut: false,
            press: None,
            drag: None,
            hover: None,
        }))
    }

    pub(super) fn can_paste(&self) -> bool {
        self.selection
            .as_ref()
            .is_some_and(|offer| events::has(offer, URI_LIST) || events::has(offer, GNOME_FILES))
    }

    fn source(&self, queue: &QueueHandle<App>, paths: &[PathBuf], cut: bool) -> WlDataSource {
        let uris = encode_list(paths);
        let mut gnome = String::from(if cut { "cut\n" } else { "copy\n" });

        for uri in uris.lines() {
            gnome.push_str(uri);
            gnome.push('\n');
        }

        let source = self.manager.create_data_source(
            queue,
            Payload::Files {
                uris: Arc::from(uris.into_bytes()),
                gnome: Arc::from(gnome.into_bytes()),
            },
        );
        source.offer(URI_LIST.into());
        source.offer(GNOME_FILES.into());

        source
    }
}

impl App {
    pub(in crate::app) fn clear_file_press(&mut self) {
        if let Some(clipboard) = &mut self.wayland_clipboard {
            clipboard.press = None;
        }
    }

    pub(in crate::app) fn watch_transfers(
        &self,
        runtime: &mut Runtime<'_, App>,
    ) -> std::io::Result<()> {
        if let Some(clipboard) = &self.wayland_clipboard {
            runtime.on_readable(clipboard.transfers.readiness(), |app, _| {
                app.clipboard_ready();
                Ok(true)
            })?;
        }

        Ok(())
    }

    pub(in crate::app) fn set_clipboard(&mut self, mut selection: Selection) {
        let cut = selection.cut;
        if cut {
            match self.clipboard.new_cut() {
                Ok(token) => selection.token = Some(token),
                Err(error) => {
                    self.report(format!("Clipboard: {error}"));
                    return;
                }
            }
        }
        let source = self
            .wayland_clipboard
            .as_ref()
            .map(|clipboard| clipboard.source(&self.window.shell.queue, &selection.paths, cut));

        if let Some((source, token)) = source.as_ref().zip(selection.token) {
            source.offer(token.mime());
        }

        if self.clipboard_request(Request::Set(selection)) {
            if let Some((clipboard, source)) = self.wayland_clipboard.as_mut().zip(source) {
                clipboard
                    .device
                    .set_selection(Some(&source), self.seat.serial());
                clipboard.owner = Some(source);
                clipboard.cut = cut;
                clipboard.publishing = true;
            }
        } else if let Some(source) = source {
            source.destroy();
        }
    }

    pub(super) fn clear_wayland_cut(&mut self) {
        if let Some(clipboard) = &mut self.wayland_clipboard
            && clipboard.cut
            && self.input.keyboard_active
        {
            clipboard.device.set_selection(None, self.seat.serial());
            clipboard.cut = false;
        }
    }

    pub(super) fn receive_clipboard(&mut self, ticket: u64, folder: PathBuf) -> bool {
        let Some(clipboard) = &mut self.wayland_clipboard else {
            return false;
        };

        let Some(offer) = clipboard.selection.as_ref() else {
            return false;
        };

        let gnome = events::has(offer, GNOME_FILES);

        if !gnome && !events::has(offer, URI_LIST) {
            return false;
        }

        match clipboard.transfers.receive(Incoming::Paste {
            ticket,
            folder,
            gnome,
            owner: clipboard.owner.clone(),
            token: events::cut_token(offer),
        }) {
            Ok(fd) => {
                let mime = if gnome { GNOME_FILES } else { URI_LIST };
                offer.receive(mime.into(), fd.as_fd());
                true
            }
            Err(error) => {
                self.report(format!("Clipboard: {error}"));
                false
            }
        }
    }

    fn clipboard_ready(&mut self) {
        loop {
            let Some(clipboard) = &mut self.wayland_clipboard else {
                return;
            };

            let (incoming, data) = match clipboard.transfers.ready() {
                Ok(Some(transfer)) => transfer,
                Ok(None) => return,
                Err(error) => {
                    self.report(format!("Data transfer: {error}"));
                    return;
                }
            };

            match incoming {
                Incoming::Text(token) => self.finish_text_paste(token, data),
                Incoming::Paste {
                    ticket,
                    folder,
                    gnome,
                    owner,
                    token,
                } => {
                    let selection = data.map(|data| {
                        let mut value = decode_selection(&data, gnome);
                        value.token = token;
                        value
                    });

                    if selection
                        .as_ref()
                        .is_ok_and(|value| value.cut && !value.paths.is_empty())
                        && owner.is_some()
                        && clipboard.owner == owner
                    {
                        self.clear_wayland_cut();
                    }

                    self.finish_external_paste(ticket, folder, selection);
                }
                Incoming::Drop {
                    folder,
                    kind,
                    offer,
                } => {
                    let paths = match data {
                        Ok(data) => decode_list(&data),
                        Err(error) => {
                            self.report(format!("Drop: {error}"));
                            offer.destroy();
                            continue;
                        }
                    };

                    if self.accept_drop(folder, kind, paths) {
                        offer.finish();
                    }

                    offer.destroy();
                }
            }
        }
    }
}

fn decode_selection(data: &[u8], gnome: bool) -> Selection {
    let (cut, bytes) = if gnome {
        let mut lines = data.splitn(2, |&byte| byte == b'\n');

        match (lines.next(), lines.next()) {
            (Some(b"cut"), Some(bytes)) => (true, bytes),
            (Some(b"copy"), Some(bytes)) => (false, bytes),
            _ => (false, &[][..]),
        }
    } else {
        (false, data)
    };

    Selection {
        paths: decode_list(bytes),
        token: None,
        cut,
    }
}
