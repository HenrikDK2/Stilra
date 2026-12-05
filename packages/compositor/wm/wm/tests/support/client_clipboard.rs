use super::*;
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
    pub(super) fn paste(&self, connection: &Connection) -> Result<(), Box<dyn std::error::Error>> {
        let offer = self.offer.as_ref().ok_or("no clipboard offer")?;
        let (mut input, output) = std::os::unix::net::UnixStream::pair()?;
        offer.receive("text/plain".into(), output.as_fd());
        connection.flush()?;
        drop(output);
        let mut text = String::new();
        input.read_to_string(&mut text)?;
        eprintln!("pasted {text}");

        Ok(())
    }

    pub(super) fn uri_paste(&self, connection: &Connection) -> std::io::Result<()> {
        if let Some(offer) = &self.offer {
            for mime in [URI_LIST, GNOME_FILES] {
                let payload = receive(offer, mime, connection)?;
                eprintln!("{mime} {}", payload.lines().collect::<Vec<_>>().join(" "));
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

    pub(super) fn uri_source_event(&self, event: wl_data_source::Event) {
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
                std::fs::File::from(fd)
                    .write_all(payload.as_bytes())
                    .unwrap();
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

fn receive(
    offer: &wl_data_offer::WlDataOffer,
    mime: &str,
    connection: &Connection,
) -> std::io::Result<String> {
    let (mut input, output) = std::os::unix::net::UnixStream::pair()?;
    offer.receive(mime.into(), output.as_fd());
    connection.flush().map_err(std::io::Error::other)?;
    drop(output);
    let mut payload = String::new();
    input.read_to_string(&mut payload)?;

    Ok(payload)
}

delegate_noop!(Client: ignore wl_data_offer::WlDataOffer);
delegate_noop!(Client: ignore wl_data_device_manager::WlDataDeviceManager);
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
                    let payload = receive(&offer, URI_LIST, connection).unwrap();
                    offer.finish();
                    offer.destroy();
                    eprintln!("uri dropped {}", payload.trim_end());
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
