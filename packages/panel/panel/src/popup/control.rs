use std::borrow::Cow;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Control {
    Dnd,
    NightLight,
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
            Self::NightLight => (
                "Night light",
                match services.color.night_light {
                    Some(true) if services.color.scheduled => "Scheduled",
                    Some(true) => "On",
                    Some(false) => "Off",
                    None => "Unavailable",
                },
            ),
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
                    .map_or("Off", |vpn| vpn.name),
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

    /// Second line of a dashboard tile: the connected network or device, else the state.
    pub fn subtitle(self, services: &crate::services::Services) -> Cow<'_, str> {
        let system = &services.system;

        match self {
            Self::Wifi => {
                let Some(network) = system.network() else {
                    return "Unavailable".into();
                };

                match network.active_wifi() {
                    Some(point) => {
                        let ssid: Vec<u8> = point.ssid().collect();

                        String::from_utf8_lossy(&ssid).into_owned().into()
                    }
                    None if network.wifi_enabled => "Not connected".into(),
                    None => "Off".into(),
                }
            }
            Self::Bluetooth => match system.bluetooth() {
                Some(adapter) if adapter.powered => {
                    let device = adapter.connected_devices().next().map(str::to_owned);

                    device.map_or("On".into(), Cow::Owned)
                }
                _ => "Off".into(),
            },
            _ => self.description(services).1.into(),
        }
    }

    /// The tile shows the accent fill: the service is switched on or connected.
    pub fn active(self, services: &crate::services::Services) -> bool {
        let system = &services.system;

        match self {
            Self::Wifi => system.network().is_some_and(|network| network.wifi_enabled),
            Self::Ethernet => system
                .network()
                .is_some_and(|network| network.ethernet_connected == Some(true)),
            Self::Vpn => system
                .network()
                .is_some_and(|network| network.vpns().any(|vpn| vpn.active.is_some())),
            Self::Bluetooth => system.bluetooth().is_some_and(|adapter| adapter.powered),
            Self::Dnd => services.media.notifications().dnd(),
            Self::NightLight => services.color.night_light == Some(true),
            _ => false,
        }
    }

    pub fn from_icon(icon: stilra_raster::IconKind) -> Option<Self> {
        use stilra_raster::IconKind::*;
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
