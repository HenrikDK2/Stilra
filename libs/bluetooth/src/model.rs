use super::DEVICE;
use stilra_dbus::object_manager::Objects;

/// First Bluetooth adapter and the devices known to the bus.
///
/// ```
/// fn count(snapshot: &stilra_bluetooth::Snapshot<'_>) -> usize {
///     snapshot.devices().count()
/// }
/// ```
pub struct Snapshot<'a> {
    /// Object path of the adapter.
    pub adapter: &'a str,
    pub powered: bool,
    pub discovering: bool,
    pub(super) objects: &'a Objects,
}

/// One device belonging to the displayed adapter.
///
/// ```
/// fn label<'a>(device: &stilra_bluetooth::Device<'a>) -> &'a str {
///     device.name
/// }
/// ```
pub struct Device<'a> {
    pub path: &'a str,
    pub name: &'a str,
    pub paired: bool,
    pub connected: bool,
    pub trusted: bool,
}

/// An action available for a Bluetooth device.
///
/// ```
/// let action = stilra_bluetooth::DeviceAction::Connect;
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeviceAction {
    Pair,
    Connect,
    Disconnect,
    Trust(bool),
}

impl Snapshot<'_> {
    pub fn devices(&self) -> impl Iterator<Item = Device<'_>> {
        self.objects.all(DEVICE).filter_map(|(path, props)| {
            if props.string("Adapter") != Some(self.adapter) {
                return None;
            }

            Some(Device {
                path,
                name: props
                    .string("Alias")
                    .or_else(|| props.string("Name"))
                    .or_else(|| props.string("Address"))
                    .unwrap_or(path),
                paired: props.flag("Paired") == Some(true),
                connected: props.flag("Connected") == Some(true),
                trusted: props.flag("Trusted") == Some(true),
            })
        })
    }

    pub fn connected_devices(&self) -> impl Iterator<Item = &str> {
        self.objects
            .all(DEVICE)
            .filter(|(_, props)| {
                props.flag("Connected") == Some(true)
                    && props.string("Adapter") == Some(self.adapter)
            })
            .filter_map(|(_, props)| props.string("Alias").or_else(|| props.string("Name")))
    }
}
