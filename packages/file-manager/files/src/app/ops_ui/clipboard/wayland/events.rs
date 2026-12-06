use std::sync::Mutex;

use stilra_app::wl::wayland_client::{
    Connection, Dispatch, WEnum, delegate_noop, event_created_child,
    protocol::{wl_data_device, wl_data_offer, wl_data_source},
};

use super::*;

#[derive(Default)]
struct Offer {
    uri_list: bool,
    gnome: bool,
    action: Option<DndAction>,
    text: Option<text::Mime>,
}

fn data(offer: &WlDataOffer) -> std::sync::MutexGuard<'_, Offer> {
    offer.data::<Mutex<Offer>>().unwrap().lock().unwrap()
}

pub(super) fn text_mime(offer: &WlDataOffer) -> Option<text::Mime> {
    data(offer).text
}

pub(super) fn has(offer: &WlDataOffer, mime: &str) -> bool {
    let data = data(offer);

    match mime {
        URI_LIST => data.uri_list,
        GNOME_FILES => data.gnome,
        _ => false,
    }
}

delegate_noop!(App: ignore WlDataDeviceManager);

impl Dispatch<WlDataOffer, Mutex<Offer>> for App {
    fn event(
        _: &mut Self,
        _: &WlDataOffer,
        event: wl_data_offer::Event,
        data: &Mutex<Offer>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let mut data = data.lock().unwrap();

        match event {
            wl_data_offer::Event::Offer { mime_type } => match mime_type.as_str() {
                URI_LIST => data.uri_list = true,
                GNOME_FILES => data.gnome = true,
                other => {
                    if let Some(mime) = text::Mime::parse(other) {
                        data.text = data.text.max(Some(mime));
                    }
                }
            },
            wl_data_offer::Event::Action {
                dnd_action: WEnum::Value(action),
            } => data.action = Some(action),
            _ => {}
        }
    }
}

impl Dispatch<WlDataSource, Payload> for App {
    fn event(
        app: &mut Self,
        source: &WlDataSource,
        event: wl_data_source::Event,
        payload: &Payload,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(clipboard) = &mut app.wayland_clipboard else {
            return;
        };

        match event {
            wl_data_source::Event::Send { mime_type, fd } => {
                let bytes = match (payload, mime_type.as_str()) {
                    (Payload::Files { uris, .. }, URI_LIST) => uris,
                    (Payload::Files { gnome, .. }, GNOME_FILES) => gnome,
                    (Payload::Text(bytes), mime) if text::Mime::parse(mime).is_some() => bytes,
                    _ => return,
                };

                if let Err(error) = clipboard.transfers.send(fd, bytes.clone())
                    && error.kind() != io::ErrorKind::BrokenPipe
                {
                    app.report(format!("Data transfer: {error}"));
                }
            }
            wl_data_source::Event::Cancelled | wl_data_source::Event::DndFinished => {
                source.destroy();

                if clipboard.drag.as_ref() == Some(source) {
                    clipboard.drag = None;
                    clipboard.drag_device = None;
                }

                if clipboard.owner.as_ref() == Some(source) {
                    clipboard.owner = None;

                    if std::mem::take(&mut clipboard.cut) {
                        app.clipboard_request(Request::CancelCut);
                    }
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<WlDataDevice, ()> for App {
    event_created_child!(App, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, Mutex::<Offer>::default())
    ]);

    fn event(
        app: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(clipboard) = &mut app.wayland_clipboard else {
            return;
        };

        match event {
            wl_data_device::Event::Selection { id } => {
                if let Some(old) = std::mem::replace(&mut clipboard.selection, id) {
                    old.destroy();
                }

                if std::mem::take(&mut clipboard.publishing) && clipboard.selection.is_some() {
                    app.trace.emit(format_args!("files-clipboard set"));
                }
            }
            wl_data_device::Event::Enter {
                serial,
                surface,
                x,
                y,
                id: Some(offer),
            } => {
                clipboard.leave();

                if &surface == app.window.role.surface() {
                    clipboard.hover = Some(Hover {
                        offer,
                        serial,
                        at: (x as i32, y as i32),
                        accepted: None,
                        actions: None,
                    });
                    app.update_drop_action();
                } else {
                    offer.destroy();
                }
            }
            wl_data_device::Event::Motion { x, y, .. } => {
                if let Some(hover) = &mut clipboard.hover {
                    hover.at = (x as i32, y as i32);
                    app.update_drop_action();
                }
            }
            wl_data_device::Event::Leave => clipboard.leave(),
            wl_data_device::Event::Drop => app.receive_drop(),
            _ => {}
        }
    }
}

impl WaylandClipboard {
    fn leave(&mut self) {
        if let Some(hover) = self.hover.take() {
            hover.offer.destroy();
        }
    }
}

impl App {
    pub(in crate::app) fn update_drop_action(&mut self) {
        let Some(clipboard) = self.wayland_clipboard.as_ref() else {
            return;
        };

        let Some(hover) = &clipboard.hover else {
            return;
        };

        let at = hover.at;
        let offered = has(&hover.offer, URI_LIST);

        let (destination, device_row) = if self.layout.list.area().contains(at.0, at.1) {
            (Some(self.current()), false)
        } else {
            let (path, device) = self.sidebar.drop_target(self.layout.sidebar, at);
            (path.map(PathBuf::as_path), device)
        };
        let same_device = destination
            .and_then(|path| self.mounts.device(path))
            .zip(clipboard.drag_device)
            .is_some_and(|(target, origin)| target == origin);
        let accepted = offered && destination.is_some();

        let preferred = if !accepted {
            DndAction::empty()
        } else if device_row || self.input.mods.ctrl() {
            DndAction::Copy
        } else if self.input.mods.shift() || same_device {
            DndAction::Move
        } else {
            DndAction::Copy
        };
        let hover = self
            .wayland_clipboard
            .as_mut()
            .unwrap()
            .hover
            .as_mut()
            .unwrap();

        if hover.accepted != Some(accepted) {
            hover
                .offer
                .accept(hover.serial, accepted.then(|| URI_LIST.into()));
            hover.accepted = Some(accepted);
        }

        let actions = if !accepted || device_row {
            preferred
        } else {
            ACTIONS
        };

        if hover.actions != Some((actions, preferred)) {
            hover.offer.set_actions(actions, preferred);
            hover.actions = Some((actions, preferred));
        }
    }

    fn drop_destination(&self, at: (i32, i32)) -> Option<PathBuf> {
        if self.layout.list.area().contains(at.0, at.1) {
            let folder = self
                .list
                .hit(self.layout, at.0, at.1)
                .and_then(|row| self.row_path(row))
                .filter(|(_, kind)| kind.is_directory())
                .map_or_else(|| self.current().to_owned(), |(path, _)| path);

            Some(folder)
        } else {
            self.sidebar.target(self.layout.sidebar, at)
        }
    }

    fn receive_drop(&mut self) {
        let Some(hover) = self
            .wayland_clipboard
            .as_mut()
            .and_then(|clipboard| clipboard.hover.take())
        else {
            return;
        };
        let destination = self.drop_destination(hover.at);
        let action = data(&hover.offer).action;

        if let Some(folder) = destination
            && let Some(action) =
                action.filter(|action| matches!(*action, DndAction::Copy | DndAction::Move))
            && hover.accepted == Some(true)
        {
            let clipboard = self.wayland_clipboard.as_mut().unwrap();
            let incoming = Incoming::Drop {
                folder,
                action,
                offer: hover.offer.clone(),
            };

            match clipboard.transfers.receive(incoming) {
                Ok(fd) => {
                    hover.offer.receive(URI_LIST.into(), fd.as_fd());
                    return;
                }
                Err(error) => self.report(format!("Drop: {error}")),
            }
        }

        hover.offer.destroy();
    }
}
