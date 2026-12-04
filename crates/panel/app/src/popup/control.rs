#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Dnd,
    NightLight,
    System,
    Wifi,
    Ethernet,
    Vpn,
    Bluetooth,
    Volume,
    Brightness,
    Notifications,
    Battery,
    Media,
}

impl Control {
    pub fn description(self, services: &crate::services::Services) -> (&'static str, &str) {
        let system = &services.system;
        let media = &services.media;

        match self {
            Self::Dnd => (
                "Do not disturb",
                if media.notifications().dnd() {
                    "On"
                } else {
                    "Off"
                },
            ),
            Self::NightLight => ("Night light", "Unavailable"),
            Self::System => ("System", std::env::consts::ARCH),
            Self::Wifi => (
                "Wi-Fi",
                if system
                    .network()
                    .is_some_and(|net| net.active_wifi().is_some())
                {
                    "Connected"
                } else {
                    "Disconnected"
                },
            ),
            Self::Ethernet => (
                "Ethernet",
                if system.network().and_then(|net| net.ethernet_connected) == Some(true) {
                    "Connected"
                } else {
                    "Disconnected"
                },
            ),
            Self::Vpn => (
                "VPN",
                system
                    .network()
                    .and_then(|net| net.vpns().find(|vpn| vpn.active.is_some()))
                    .map_or("Disconnected", |vpn| vpn.name),
            ),
            Self::Bluetooth => (
                "Bluetooth",
                if system.bluetooth().is_some_and(|adapter| adapter.powered) {
                    "On"
                } else {
                    "Off"
                },
            ),
            Self::Volume => (
                "Sound output",
                media
                    .audio()
                    .default_sink()
                    .map_or("", |sink| sink.label.as_str()),
            ),
            Self::Brightness => ("Brightness", "Backlight"),
            Self::Notifications => (
                "Notifications",
                media
                    .notifications()
                    .history()
                    .iter()
                    .find(|entry| entry.open)
                    .map_or("No notifications", |entry| entry.summary.as_str()),
            ),
            Self::Battery => (
                "Battery",
                if system.battery().is_some_and(|battery| battery.charging) {
                    "Charging"
                } else {
                    "Discharging"
                },
            ),
            Self::Media => (
                "Media",
                media
                    .players()
                    .active()
                    .map_or("", |player| player.title.as_str()),
            ),
        }
    }

    pub fn from_icon(icon: shared_raster::IconKind) -> Option<Self> {
        use shared_raster::IconKind::*;
        Some(match icon {
            Wifi(_) | WifiOff => Self::Wifi,
            Ethernet | EthernetOff => Self::Ethernet,
            Vpn => Self::Vpn,
            Bluetooth => Self::Bluetooth,
            VolumeMute | VolumeLow | VolumeHigh => Self::Volume,
            Brightness => Self::Brightness,
            Bell | DoNotDisturb => Self::Notifications,
            Battery { .. } => Self::Battery,
            Pause | Play => Self::Media,
            _ => return None,
        })
    }
}
