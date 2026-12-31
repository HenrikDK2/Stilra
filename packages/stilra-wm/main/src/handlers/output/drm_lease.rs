//! Device-free DRM lease simulation for the headless fake KMS device.
use crate::handlers::user_data::Data;
use crate::handlers::*;
use std::{os::fd::AsFd, sync::Mutex};
use stilra_sys::eventfd::EventFd;
use wayland_protocols::wp::drm_lease::v1::server::{
    wp_drm_lease_connector_v1 as connector, wp_drm_lease_device_v1 as device,
    wp_drm_lease_request_v1 as request, wp_drm_lease_v1 as lease,
};

const CONNECTOR_ID: u32 = 91;

struct Binding {
    device: device::WpDrmLeaseDeviceV1,
    connector: Option<connector::WpDrmLeaseConnectorV1>,
}

#[derive(Default)]
pub(crate) struct FakeLeases {
    bindings: Vec<Binding>,
    active: Option<lease::WpDrmLeaseV1>,
}

impl Binding {
    fn advertise(&mut self, display: &DisplayHandle) {
        let Some(client) = self.device.client() else {
            return;
        };

        if let Ok(connector) = client.create_resource::<connector::WpDrmLeaseConnectorV1, _, State>(
            display,
            1,
            Data(self.device.clone()),
        ) {
            self.device.connector(&connector);
            connector.name("FAKE-VR-1".into());
            connector.description("Fake non-desktop connector".into());
            connector.connector_id(CONNECTOR_ID);
            connector.done();
            self.connector = Some(connector);
        }
    }
}

impl FakeLeases {
    fn reap(&mut self, display: &DisplayHandle) {
        self.bindings.retain(|binding| binding.device.is_alive());

        if self.active.as_ref().is_some_and(|lease| !lease.is_alive()) {
            self.restore(display);
        }
    }

    fn restore(&mut self, display: &DisplayHandle) {
        self.active = None;
        self.bindings.retain(|binding| binding.device.is_alive());

        for binding in &mut self.bindings {
            binding.advertise(display);
            binding.device.done();
        }
    }
}

pub(in crate::handlers) fn register(display: &DisplayHandle) {
    display.create_global::<State, device::WpDrmLeaseDeviceV1, _>(1, Data(()));
}

restricted!(device::WpDrmLeaseDeviceV1, |state, object| {
    let Ok(fd) = EventFd::new(0, false) else {
        object.post_error(0u32, "cannot allocate fake DRM descriptor");
        return;
    };

    let display = object.handle().upgrade().expect("bound global").into();
    state.displays.leases.reap(&display);
    object.drm_fd(fd.as_fd());
    let mut binding = Binding {
        device: object,
        connector: None,
    };

    if state.displays.leases.active.is_none() {
        binding.advertise(&display);
    }

    binding.device.done();
    state.displays.leases.bindings.push(binding);
});

struct LeaseRequest {
    device: device::WpDrmLeaseDeviceV1,
    connector: Mutex<Option<connector::WpDrmLeaseConnectorV1>>,
}

unbound!(LeaseRequest);

impl Dispatch<device::WpDrmLeaseDeviceV1, Data<()>> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &device::WpDrmLeaseDeviceV1,
        message: device::Request,
        _: &Data<()>,
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        match message {
            device::Request::CreateLeaseRequest { id } => {
                init.init(
                    id,
                    LeaseRequest {
                        device: object.clone(),
                        connector: Mutex::default(),
                    },
                );
            }
            device::Request::Release => {
                state
                    .displays
                    .leases
                    .bindings
                    .retain(|binding| binding.device != *object);
                object.released();
            }
            _ => {}
        }
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        object: &device::WpDrmLeaseDeviceV1,
        _: &Data<()>,
    ) {
        state
            .displays
            .leases
            .bindings
            .retain(|binding| binding.device != *object);
    }
}

requests!(
    connector::WpDrmLeaseConnectorV1,
    Data<device::WpDrmLeaseDeviceV1>,
    |_state, _object, _message, _data, _init| {}
);

requests!(
    request::WpDrmLeaseRequestV1,
    LeaseRequest,
    |state, object, message, data, init| {
        let mut selected = data.connector.lock().unwrap();

        match message {
            request::Request::RequestConnector { connector } => {
                if connector
                    .data::<Data<device::WpDrmLeaseDeviceV1>>()
                    .map(|d| &d.0)
                    != Some(&data.device)
                {
                    object.post_error(
                        request::Error::WrongDevice,
                        "connector belongs to another device",
                    );
                } else if selected.is_some() {
                    object.post_error(
                        request::Error::DuplicateConnector,
                        "connector already requested",
                    );
                } else {
                    *selected = Some(connector);
                }
            }
            request::Request::Submit { id } => {
                let Some(connector) = selected.take() else {
                    object.post_error(request::Error::EmptyLease, "no connector requested");
                    return;
                };

                let lease = init.init(id, Data(()));
                let display = lease.handle().upgrade().expect("new lease").into();
                state.displays.leases.reap(&display);
                let available = state
                    .displays
                    .leases
                    .bindings
                    .iter()
                    .any(|binding| binding.connector.as_ref() == Some(&connector));

                if available && let Ok(fd) = EventFd::new(0, false) {
                    for binding in &mut state.displays.leases.bindings {
                        if let Some(connector) = binding.connector.take().filter(Resource::is_alive)
                        {
                            connector.withdrawn();
                        }

                        binding.device.done();
                    }

                    lease.lease_fd(fd.as_fd());
                    state.displays.leases.active = Some(lease);
                } else {
                    lease.finished();
                }
            }
            _ => {}
        }
    }
);

impl Dispatch<lease::WpDrmLeaseV1, Data<()>> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &lease::WpDrmLeaseV1,
        _: lease::Request,
        _: &Data<()>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        object: &lease::WpDrmLeaseV1,
        _: &Data<()>,
    ) {
        if state.displays.leases.active.as_ref() == Some(object)
            && let Some(handle) = object.handle().upgrade()
        {
            state.displays.leases.restore(&handle.into());
        }
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn destroyed_lease_device_is_pruned_from_fake_leases() {
    let mut scene = crate::testing::scene::Scene::new(1);
    let client = scene.clients[0].0.clone();
    let dev = client
        .create_resource::<device::WpDrmLeaseDeviceV1, _, State>(
            &scene.display.handle(),
            1,
            Data(()),
        )
        .unwrap();
    scene.state.displays.leases.bindings.push(Binding {
        device: dev.clone(),
        connector: None,
    });
    assert_eq!(scene.state.displays.leases.bindings.len(), 1);

    <State as Dispatch<device::WpDrmLeaseDeviceV1, Data<()>>>::destroyed(
        &mut scene.state,
        client.id(),
        &dev,
        &Data(()),
    );
    assert!(scene.state.displays.leases.bindings.is_empty());
}
