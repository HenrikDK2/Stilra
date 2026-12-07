use super::DEVICE;
use stilra_dbus::object_manager::Objects;

stilra_dbus::proxy_properties! {
    struct DeviceProperties<'a> {
        alias: &'a str = "Alias" => Text,
        name: &'a str = "Name" => Text,
        address: &'a str = "Address" => Text,
        icon: &'a str = "Icon" => Text,
        paired: bool = "Paired" => Bool,
        connected: bool = "Connected" => Bool,
        trusted: bool = "Trusted" => Bool,
    }
}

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
    pub icon: Option<&'a str>,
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

            let props = DeviceProperties::read_fields(|key| props.get(key));
            Some(Device {
                path,
                name: props.alias.or(props.name).or(props.address).unwrap_or(path),
                icon: props.icon,
                paired: props.paired.unwrap_or(false),
                connected: props.connected.unwrap_or(false),
                trusted: props.trusted.unwrap_or(false),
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
