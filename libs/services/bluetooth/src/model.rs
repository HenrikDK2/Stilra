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

/// Current Bluetooth adapter and the devices known to the bus.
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

impl<'a> Snapshot<'a> {
    pub(super) fn current(objects: &'a Objects, owned: Option<&'a str>) -> Option<Self> {
        let (adapter, props) = owned
            .and_then(|path| objects.get(path, super::ADAPTER).map(|props| (path, props)))
            .or_else(|| objects.all(super::ADAPTER).next())?;
        Some(Self {
            adapter,
            powered: props.flag("Powered")?,
            discovering: owned == Some(adapter),
            objects,
        })
    }

    pub fn devices(&self) -> impl Iterator<Item = Device<'_>> {
        self.objects.all(DEVICE).filter_map(|(path, props)| {
            if props.string("Adapter") != Some(self.adapter) {
                return None;
            }

            let props = DeviceProperties::read_fields(|key| props.get(key));
            Some(Device {
                path,
                name: props
                    .alias
                    .and_then(safe_label)
                    .or_else(|| props.name.and_then(safe_label))
                    .or_else(|| props.address.and_then(safe_label))
                    .unwrap_or(path),
                icon: props.icon.and_then(safe_label),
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
            .filter_map(|(_, props)| {
                props
                    .string("Alias")
                    .and_then(safe_label)
                    .or_else(|| props.string("Name").and_then(safe_label))
                    .or_else(|| props.string("Address").and_then(safe_label))
            })
    }
}

fn is_unsafe_char(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
        )
}

fn safe_label(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 256 || trimmed.chars().any(is_unsafe_char) {
        return None;
    }
    Some(trimmed)
}

#[cfg(test)]
mod tests {
    use super::safe_label;

    #[test]
    fn safe_label_screens_control_and_bidi_override_characters() {
        assert_eq!(safe_label("  Headphones  "), Some("Headphones"));
        assert_eq!(safe_label("Bad\x1b[31mName"), None);
        assert_eq!(safe_label("Spoof\u{202E}txt"), None);
        assert_eq!(safe_label("Line\nBreak"), None);
        assert_eq!(safe_label(&"a".repeat(257)), None);
    }
}
