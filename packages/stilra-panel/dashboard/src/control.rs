use panel_system::network::VpnState;
use std::borrow::Cow;
use stilra_raster::IconKind;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    Workspace(usize),
    Status(Control),
    /// The month calendar anchored at the rail clock.
    Calendar,
    /// The Sharing popover of the LIVE chip.
    Live,
    ZeroTier,
    /// Text tooltip of the rail widget at this index.
    AppTip(usize),
    /// Window previews of the app tile at this rail widget index.
    Previews(usize),
    /// Context menu of the app tile at this rail widget index.
    AppMenu(usize),
}

impl Detail {
    #[inline]
    pub fn reveals(self) -> bool {
        matches!(
            self,
            Self::Calendar | Self::Live | Self::ZeroTier | Self::AppTip(_)
        )
    }

    #[inline]
    pub fn vertical_offset(self, height: i32, anchor: stilra_ui::Rect, header_center: i32) -> i32 {
        match self {
            Detail::Workspace(_) => (24 + height / 2 - anchor.y - anchor.height / 2).max(0),
            Detail::Live | Detail::ZeroTier => {
                height / 2 - crate::drawer::POPOVER_SHADOW - header_center
            }
            _ => 0,
        }
    }
}

pub fn battery_glyph(battery: panel_system::battery::Battery) -> IconKind {
    let level = battery.percent.round().clamp(0., 100.) as u8;
    let charging = battery.charging;

    if charging || battery.external_power == Some(true) {
        IconKind::BatteryExternal { level, charging }
    } else {
        IconKind::Battery { level, charging }
    }
}

/// Whether the charge is low enough to warn about.
pub fn battery_low(level: u8, charging: bool) -> bool {
    level < 15 && !charging
}

pub fn battery_status(battery: panel_system::battery::Battery) -> String {
    let (seconds, suffix) = if battery.charging {
        (battery.time_to_full, "to full")
    } else if battery.external_power == Some(true) {
        (None, "")
    } else {
        (battery.time_to_empty, "left")
    };

    if let Some(seconds) = seconds {
        let minutes = (seconds as u64).div_ceil(60);
        return match (minutes / 60, minutes % 60) {
            (0, mins) => format!("{mins} min {suffix}"),
            (hours, 0) => format!("{hours} h {suffix}"),
            (hours, mins) => format!("{hours} h {mins} min {suffix}"),
        };
    }

    battery_power_name(battery).into()
}

pub fn battery_power_name(battery: panel_system::battery::Battery) -> &'static str {
    if battery.charging {
        "Charging"
    } else if battery.full {
        "Fully charged"
    } else if battery.external_power == Some(true) {
        "Plugged in"
    } else if battery.external_power == Some(false) {
        "On battery"
    } else {
        "Power state unknown"
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Control {
    Dnd,
    NightLight,
    Wifi,
    Ethernet,
    Vpn,
    Bluetooth,
    Volume,
    /// Default input: level and mute under the output volume.
    Microphone,
    Brightness,
    Notifications,
    Battery,
    Media,
}

impl Control {
    pub fn description(self, services: crate::ServiceView<'_>) -> (&str, &str) {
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
                    .and_then(|net| net.vpns().find(|vpn| vpn.state != VpnState::Off))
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
            Self::Microphone => (
                "Microphone",
                media
                    .audio()
                    .default_source()
                    .map_or("", |source| source.label.as_str()),
            ),
            Self::Brightness => ("Brightness", "Backlight"),
            Self::Notifications => (
                "Notifications",
                media.notifications().history().front().map_or_else(
                    || {
                        if media.notifications().available() {
                            "No notifications"
                        } else {
                            "History unavailable"
                        }
                    },
                    |entry| entry.summary.as_str(),
                ),
            ),
            Self::Battery => (
                "Battery",
                if system.battery().is_some_and(|battery| battery.charging) {
                    "Charging"
                } else {
                    "Discharging"
                },
            ),
            Self::Media => media
                .players()
                .active()
                .map_or(("Media", ""), media_description),
        }
    }

    /// Second line of a dashboard tile: the connected network or device, else the state.
    pub fn subtitle(self, services: crate::ServiceView<'_>) -> Cow<'_, str> {
        let system = &services.system;

        match self {
            Self::Wifi => {
                let Some(network) = system.network() else {
                    return "Unavailable".into();
                };

                match network.active_wifi() {
                    Some(point) => point.ssid().to_string().into(),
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
            Self::Media => self.description(services).0.into(),
            _ => self.description(services).1.into(),
        }
    }

    /// The tile shows the accent fill: the service is switched on or connected.
    pub fn active(self, services: crate::ServiceView<'_>) -> bool {
        let system = &services.system;

        match self {
            Self::Wifi => system.network().is_some_and(|network| network.wifi_enabled),
            Self::Ethernet => system
                .network()
                .is_some_and(|network| network.ethernet_connected == Some(true)),
            Self::Vpn => system
                .network()
                .is_some_and(|network| network.vpns().any(|vpn| vpn.state != VpnState::Off)),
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
            Vpn | VpnOff | VpnConnecting => Self::Vpn,
            Bluetooth => Self::Bluetooth,
            VolumeMute | VolumeLow | VolumeHigh => Self::Volume,
            Brightness => Self::Brightness,
            Bell | DoNotDisturb => Self::Notifications,
            Battery { .. } | BatteryExternal { .. } => Self::Battery,
            Pause | Play => Self::Media,
            _ => return None,
        })
    }
}

fn media_description(player: &panel_media::Player) -> (&str, &str) {
    let detail = player
        .artists
        .iter()
        .find(|artist| !artist.is_empty())
        .map_or_else(|| player.app_id(), String::as_str);
    let title = if player.title.is_empty() {
        "Media"
    } else {
        &player.title
    };
    (detail, title)
}
