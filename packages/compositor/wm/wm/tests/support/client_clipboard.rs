use super::*;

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
}

delegate_noop!(Client: ignore wl_data_offer::WlDataOffer);
delegate_noop!(Client: ignore wl_data_device_manager::WlDataDeviceManager);
impl Dispatch<wl_data_device::WlDataDevice, ()> for Client {
    fn event(
        client: &mut Self,
        _: &wl_data_device::WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_device::Event::Selection { id } = event {
            client.offer = id;

            if client.offer.is_some() {
                eprintln!("selection")
            }
        }
    }

    wayland_client::event_created_child!(
        Client,
        wl_data_device::WlDataDevice,
        [0 => (wl_data_offer::WlDataOffer, ())]
    );
}
