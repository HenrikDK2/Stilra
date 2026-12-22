use std::sync::Mutex;

use stilra_app::text_field::TextMime;
use stilra_app::wl::wayland_client::{
    Connection, Dispatch, WEnum, delegate_noop, event_created_child,
    protocol::{wl_data_device, wl_data_offer, wl_data_source},
};

use super::*;

#[derive(Default)]
struct Offer {
    uri_list: bool,
    gnome: bool,
    token: Option<CutToken>,
    action: Option<DndAction>,
    text: Option<TextMime>,
}

fn data(offer: &WlDataOffer) -> std::sync::MutexGuard<'_, Offer> {
    let data = offer.data::<Mutex<Offer>>();
    data.expect("every offer is created with one")
        .lock()
        .unwrap()
}

pub(super) fn cut_token(offer: &WlDataOffer) -> Option<CutToken> {
    data(offer).token
}

pub(super) fn text_mime(offer: &WlDataOffer) -> Option<TextMime> {
    data(offer).text
}

pub(super) fn action(offer: &WlDataOffer) -> Option<DndAction> {
    data(offer).action.filter(|action| !action.is_empty())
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
        app: &mut Self,
        offer: &WlDataOffer,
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
                    if let Some(token) = CutToken::parse(other) {
                        data.token = Some(token);
                    } else if let Some(mime) = TextMime::parse(other) {
                        data.text = data.text.max(Some(mime));
                    }
                }
            },
            wl_data_offer::Event::Action {
                dnd_action: WEnum::Value(action),
            } => {
                data.action = Some(action);
                drop(data);

                if let Some(hover) = app
                    .wayland_clipboard
                    .as_ref()
                    .and_then(|clipboard| clipboard.hover.as_ref())
                    && &hover.offer == offer
                    && let Some(target) = &hover.target
                {
                    app.damage.add(target.area);
                }
            }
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
                    (Payload::Files { gnome, .. }, mime) if CutToken::parse(mime).is_some() => {
                        gnome
                    }
                    (Payload::Text(bytes), mime) if TextMime::parse(mime).is_some() => bytes,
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

                if clipboard
                    .drag
                    .as_ref()
                    .is_some_and(|drag| &drag.source == source)
                {
                    clipboard.drag = None;
                }

                if clipboard.owner.as_ref() == Some(source) {
                    clipboard.owner = None;

                    if std::mem::take(&mut clipboard.cut) {
                        app.clipboard_request(Request::CancelCut);
                    }
                }
            }
            wl_data_source::Event::Target { mime_type } => {
                if let Some(drag) = clipboard
                    .drag
                    .as_mut()
                    .filter(|drag| &drag.source == source)
                {
                    drag.accepted = mime_type.is_some();
                }
            }
            wl_data_source::Event::Action {
                dnd_action: WEnum::Value(action),
            } => {
                if let Some(drag) = clipboard
                    .drag
                    .as_mut()
                    .filter(|drag| &drag.source == source)
                {
                    drag.action = action;
                }
            }
            wl_data_source::Event::DndDropPerformed => {
                if let Some(drag) = clipboard
                    .drag
                    .as_mut()
                    .filter(|drag| &drag.source == source)
                {
                    drag.accepted = false;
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
                app.leave_drop();
                let clipboard = app.wayland_clipboard.as_mut().expect("checked above");

                if &surface == app.window.role.surface() {
                    clipboard.hover = Some(Hover {
                        offer,
                        serial,
                        at: (x as i32, y as i32),
                        accepted: None,
                        actions: None,
                        target: None,
                        scroll_due: None,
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
            wl_data_device::Event::Leave => app.leave_drop(),
            wl_data_device::Event::Drop => app.receive_drop(),
            _ => {}
        }
    }
}

impl App {
    fn receive_drop(&mut self) {
        let Some(hover) = self
            .wayland_clipboard
            .as_mut()
            .and_then(|clipboard| clipboard.hover.take())
        else {
            return;
        };
        let action = action(&hover.offer);

        if let Some(target) = hover.target {
            self.damage.add(target.area);

            if let Some(index) = target.pin {
                if action == Some(DndAction::Copy) {
                    hover.offer.finish();
                }

                hover.offer.destroy();
                self.pin_bookmark(target.folder, index);
                return;
            }

            let kind = match action {
                Some(DndAction::Copy) => Some(Kind::Copy),
                Some(DndAction::Move) => Some(Kind::Move),
                Some(DndAction::Ask) if hover.actions == Some((DndAction::Ask, DndAction::Ask)) => {
                    hover.offer.set_actions(DndAction::Copy, DndAction::Copy);
                    Some(Kind::Link)
                }
                _ => None,
            };

            if let Some(kind) = kind
                && hover.accepted == Some(true)
                && self.receive_drop_paths(&hover.offer, target.folder, kind)
            {
                return;
            }
        }

        hover.offer.destroy();
    }

    fn receive_drop_paths(&mut self, offer: &WlDataOffer, folder: PathBuf, kind: Kind) -> bool {
        let clipboard = self
            .wayland_clipboard
            .as_mut()
            .expect("the drop came from it");
        let incoming = Incoming::Drop {
            folder,
            kind,
            offer: offer.clone(),
        };

        match clipboard.transfers.receive(incoming) {
            Ok(fd) => {
                offer.receive(URI_LIST.into(), fd.as_fd());
                return true;
            }
            Err(error) => self.report(format!("Drop: {error}")),
        }

        false
    }
}
