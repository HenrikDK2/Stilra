//! The caps on data-control devices.

use crate::selection::ControlDevice;
use wayland_server::backend::ObjectId;

/// Most data-control devices one client may hold at once.
pub const MAX_CONTROL_DEVICES_PER_CLIENT: usize = 16;
/// Hard cap across all clients on tracked data-control devices.
const MAX_TOTAL_CONTROL_DEVICES: usize = 128;

/// Prunes dead devices and checks per-client and total caps before accepting a new device.
pub fn accept_control_device(
    controls: &mut Vec<Box<dyn ControlDevice>>,
    device_id: &ObjectId,
) -> bool {
    controls.retain(|d| d.is_alive());
    if controls.len() >= MAX_TOTAL_CONTROL_DEVICES {
        return false;
    }

    let client_devices = controls.iter().filter(|d| d.same_client(device_id)).count();
    client_devices < MAX_CONTROL_DEVICES_PER_CLIENT
}
