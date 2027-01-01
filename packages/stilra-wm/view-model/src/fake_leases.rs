//! Objects of the device-free DRM lease simulation on the headless fake KMS device.
use wayland_protocols::wp::drm_lease::v1::server::{
    wp_drm_lease_connector_v1 as connector, wp_drm_lease_device_v1 as device,
    wp_drm_lease_v1 as lease,
};

pub struct Binding {
    pub device: device::WpDrmLeaseDeviceV1,
    pub connector: Option<connector::WpDrmLeaseConnectorV1>,
}

#[derive(Default)]
pub struct FakeLeases {
    pub bindings: Vec<Binding>,
    pub active: Option<lease::WpDrmLeaseV1>,
}
