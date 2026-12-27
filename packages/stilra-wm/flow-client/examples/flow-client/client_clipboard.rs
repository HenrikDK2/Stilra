use super::*;
use selection::Target;
use stilra_wlclient::noop_core;
use wl_data_device_manager::DndAction;

pub(super) const URI_LIST: &str = "text/uri-list";
pub(super) const GNOME_FILES: &str = "x-special/gnome-copied-files";

pub(super) fn uri_manager(
    manager: wl_data_device_manager::WlDataDeviceManager,
    source: &wl_data_source::WlDataSource,
) -> Option<wl_data_device_manager::WlDataDeviceManager> {
    if std::env::args().nth(2).as_deref() != Some("uri") {
        return None;
    }

    source.offer(URI_LIST.into());
    source.offer(GNOME_FILES.into());

    Some(manager)
}

impl Client {
    pub(super) fn paste(
        &mut self,
        queue: &mut wayland_client::EventQueue<Self>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let offer = self.offer.as_ref().ok_or("no clipboard offer")?;
        offer.receive(
            "text/plain".into(),
            self.transfers.receive(Target::Clipboard)?.as_fd(),
        );
        self.drive_selection(queue)
    }

    pub(super) fn uri_paste(&mut self) -> std::io::Result<()> {
        if let Some(offer) = &self.offer {
            for mime in [URI_LIST, GNOME_FILES] {
                offer.receive(
                    mime.into(),
                    self.transfers.receive(Target::Uri(mime))?.as_fd(),
                );
            }
        }

        Ok(())
    }

    pub(super) fn uri_start_drag(
        &self,
        serial: u32,
        connection: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        let Some(manager) = &self.uri_manager else {
            return;
        };

        if std::env::var_os("FLOW_FILE_URI").is_some() {
            let source = manager.create_data_source(queue, ());
            source.offer(URI_LIST.into());
            source.set_actions(DndAction::Copy | DndAction::Move);
            self.data_device
                .start_drag(Some(&source), &self.surface, None, serial);
            harness::Announce::after_sync(connection, queue, "uri drag started");
        }
    }

    pub(super) fn uri_source_event(&mut self, event: wl_data_source::Event) {
        match event {
            wl_data_source::Event::Send { mime_type, fd } => {
                let payload = if let Ok(uri) = std::env::var("FLOW_FILE_URI") {
                    match mime_type.as_str() {
                        URI_LIST => format!("{uri}\r\n"),
                        GNOME_FILES => format!("copy\n{uri}\n"),
                        _ => "selected text".into(),
                    }
                } else {
                    "selected text".into()
                };

                self.transfers
                    .send(fd, payload.as_bytes())
                    .expect("send clipboard");
            }
            wl_data_source::Event::Action { dnd_action } => {
                eprintln!("uri source action {dnd_action:?}")
            }
            wl_data_source::Event::Target { mime_type } => eprintln!("uri target {mime_type:?}"),
            wl_data_source::Event::DndFinished => eprintln!("uri drag finished"),
            wl_data_source::Event::Cancelled if self.uri_manager.is_some() => {
                eprintln!("uri source cancelled")
            }
            _ => {}
        }
    }
}

noop_core!(Client: wl_data_offer::WlDataOffer, wl_data_device_manager::WlDataDeviceManager);
impl Dispatch<wl_data_device::WlDataDevice, ()> for Client {
    fn event(
        client: &mut Self,
        _: &wl_data_device::WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        connection: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_data_device::Event::Selection { id } = event {
            if let Some(old) = client.offer.take() {
                old.destroy();
            }

            client.offer = id;

            if client.offer.is_some() {
                eprintln!("selection")
            }
        } else if client.uri_manager.is_some() {
            match event {
                wl_data_device::Event::Enter {
                    serial,
                    id: Some(offer),
                    ..
                } => {
                    offer.accept(serial, Some(URI_LIST.into()));
                    offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Move);
                    client.drag_offer = Some(offer);
                    harness::Announce::after_sync(connection, queue, "uri drag entered");
                }
                wl_data_device::Event::Motion { .. } => eprintln!("uri drag motion"),
                wl_data_device::Event::Leave => {
                    if let Some(offer) = client.drag_offer.take() {
                        offer.destroy();
                    }

                    eprintln!("uri drag left");
                }
                wl_data_device::Event::Drop => {
                    let offer = client.drag_offer.take().unwrap();
                    let writer = client
                        .transfers
                        .receive(Target::Drop(offer.clone()))
                        .expect("receive drop");
                    offer.receive(URI_LIST.into(), writer.as_fd());
                }
                _ => {}
            }
        }
    }

    wayland_client::event_created_child!(
        Client,
        wl_data_device::WlDataDevice,
        [0 => (wl_data_offer::WlDataOffer, ())]
    );
}
