use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, delegate_noop};
use wayland_protocols::wp::drm_lease::v1::client::{
    wp_drm_lease_connector_v1 as connector, wp_drm_lease_device_v1 as device,
    wp_drm_lease_request_v1 as request, wp_drm_lease_v1 as lease,
};

#[derive(Default)]
struct Probe {
    device_fd: bool,
    connectors: Vec<connector::WpDrmLeaseConnectorV1>,
    ids: Vec<u32>,
    withdrawn: usize,
    granted: usize,
    denied: usize,
}

delegate_noop!(Probe: ignore request::WpDrmLeaseRequestV1);

impl
    Dispatch<
        wayland_client::protocol::wl_registry::WlRegistry,
        wayland_client::globals::GlobalListContents,
    > for Probe
{
    fn event(
        _: &mut Self,
        _: &wayland_client::protocol::wl_registry::WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &wayland_client::globals::GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<device::WpDrmLeaseDeviceV1, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &device::WpDrmLeaseDeviceV1,
        event: device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            device::Event::DrmFd { fd } => {
                assert_eq!(
                    stilra_sys::eventfd::EventFd::from_fd(fd).read().unwrap(),
                    None
                );
                state.device_fd = true;
            }
            device::Event::Connector { id } => {
                assert!(state.device_fd);
                state.connectors.push(id);
            }
            _ => {}
        }
    }

    wayland_client::event_created_child!(Probe, device::WpDrmLeaseDeviceV1, [
        device::EVT_CONNECTOR_OPCODE => (connector::WpDrmLeaseConnectorV1, ())
    ]);
}

impl Dispatch<connector::WpDrmLeaseConnectorV1, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &connector::WpDrmLeaseConnectorV1,
        event: connector::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            connector::Event::ConnectorId { connector_id } => state.ids.push(connector_id),
            connector::Event::Withdrawn => state.withdrawn += 1,
            _ => {}
        }
    }
}

impl Dispatch<lease::WpDrmLeaseV1, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &lease::WpDrmLeaseV1,
        event: lease::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            lease::Event::LeaseFd { leased_fd } => {
                assert_eq!(
                    stilra_sys::eventfd::EventFd::from_fd(leased_fd)
                        .read()
                        .unwrap(),
                    None
                );
                state.granted += 1;
            }
            lease::Event::Finished => state.denied += 1,
            _ => {}
        }
    }
}

pub(super) fn run(mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (_, globals, mut queue) = super::harness::connect::<Probe>()?;
    let q = queue.handle();
    let binding = globals.bind::<device::WpDrmLeaseDeviceV1, _, _>(&q, 1..=1, ());

    if mode == "drm-lease-absent" {
        assert!(binding.is_err());
        return Ok(());
    }

    let device = binding?;
    let mut probe = Probe::default();
    queue.roundtrip(&mut probe)?;
    assert_eq!(probe.connectors.len(), 1);
    let connector = probe.connectors[0].clone();

    if mode == "drm-lease-watch" {
        eprintln!("lease watching");

        while probe.connectors.len() < 2 {
            queue.blocking_dispatch(&mut probe)?;
        }

        assert_eq!(probe.withdrawn, 1);
        assert_eq!(probe.ids, [91, 91]);
        assert_ne!(probe.connectors[0].id(), probe.connectors[1].id());
        return Ok(());
    }

    let request = device.create_lease_request(&q, ());
    request.request_connector(&connector);
    let active = request.submit(&q, ());

    if mode == "drm-lease-owner" {
        queue.roundtrip(&mut probe)?;
        assert_eq!(probe.granted, 1);
        eprintln!("lease granted");
        std::io::stdin().read_line(&mut String::new())?;
        return Ok(());
    }

    let competing = device.create_lease_request(&q, ());
    competing.request_connector(&connector);
    let denied = competing.submit(&q, ());
    queue.roundtrip(&mut probe)?;
    assert_eq!((probe.granted, probe.denied, probe.withdrawn), (1, 1, 1));

    denied.destroy();
    active.destroy();
    queue.roundtrip(&mut probe)?;
    assert_eq!(probe.connectors.len(), 2);
    assert_ne!(probe.connectors[0].id(), probe.connectors[1].id());
    assert_eq!(probe.ids, [91, 91]);

    device.release();
    queue.roundtrip(&mut probe)?;
    assert!(!device.is_alive());

    Ok(())
}
