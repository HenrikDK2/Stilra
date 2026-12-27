//! Detail list rows built from the service snapshots, one function per control.

use super::{Action, Kind, LevelTarget, Row};
use crate::{dashboard::popup::Control, status::services::Services};
use panel_system::bluetooth::DeviceAction;
use stilra_raster::IconKind;

/// Collects rows for one detail list.
#[derive(Default)]
struct Rows(Vec<Row>);

impl Rows {
    /// Adds a row and returns it for the optional parts.
    fn add(&mut self, label: impl Into<String>, action: Option<Action>, active: bool) -> &mut Row {
        self.0.push(Row {
            label: label.into(),
            action,
            active,
            kind: Kind::Item,
            icon: None,
            secured: false,
            quiet: false,
            note: std::borrow::Cow::Borrowed(""),
        });

        self.0.last_mut().expect("the row was just added")
    }

    fn section(&mut self, label: &str) {
        self.add(label, None, false).kind = Kind::Section;
    }

    fn text(&mut self, label: impl Into<String>) {
        self.add(label, None, false).kind = Kind::Text;
    }

    fn reading(
        &mut self,
        label: &str,
        value: impl Into<std::borrow::Cow<'static, str>>,
    ) -> &mut Row {
        let row = self.add(label, None, false);
        row.kind = Kind::Property;
        row.note = value.into();
        row
    }
}

/// The rows of the detail list for `control`.
pub(super) fn snapshot(
    control: Option<Control>,
    services: &Services,
    text: &mut stilra_ui::Text,
    applications: bool,
    ready: impl FnMut(&str) -> bool,
) -> Vec<Row> {
    let mut rows = Rows::default();

    match control {
        Some(Control::Volume) if applications => streams(&mut rows, services),
        Some(Control::Volume) => volume(&mut rows, services.media.audio()),
        Some(Control::Wifi) => wifi(&mut rows, services),
        Some(Control::Ethernet) => ethernet(&mut rows, services),
        Some(Control::Vpn) => vpn(&mut rows, services),
        Some(Control::Bluetooth) => bluetooth(&mut rows, services),
        Some(Control::Notifications) => {
            rows.0 = super::notices::rows(services.media.notifications(), text, ready)
        }
        _ => {}
    }

    rows.0
}

/// Outputs, microphones, and volume controls for the default input and playback streams.
fn volume(rows: &mut Rows, audio: &panel_media::Audio) {
    if !audio.outputs.is_empty() {
        rows.section("Output");
    }

    for sink in default_first(&audio.outputs, audio.default_name.as_ref()) {
        let default = audio.default_name.as_ref() == Some(&sink.name);
        let action = Some(Action::Output(sink.name.clone()));

        let row = rows.add(sink.label.clone(), action, default);
        row.icon = Some(IconKind::VolumeHigh);

        if default {
            row.kind = Kind::Level(LevelTarget::Output, percent(sink), sink.muted);
        }
    }

    if !audio.inputs.is_empty() {
        rows.section("Input");

        for source in default_first(&audio.inputs, audio.default_input_name.as_ref()) {
            let default = audio.default_input_name.as_ref() == Some(&source.name);
            let action = Some(Action::Input(source.name.clone()));
            let row = rows.add(source.label.clone(), action, default);
            row.icon = Some(IconKind::Microphone);

            if default {
                row.kind = Kind::Level(
                    LevelTarget::Input(source.index),
                    percent(source),
                    source.muted,
                );
            }
        }
    }
}

/// The device named `default` first, the rest in their order.
fn default_first<'a>(
    devices: &'a [panel_media::Endpoint],
    default: Option<&'a String>,
) -> impl Iterator<Item = &'a panel_media::Endpoint> {
    let first = devices
        .iter()
        .filter(move |device| Some(&device.name) == default);
    let rest = devices
        .iter()
        .filter(move |device| Some(&device.name) != default);

    first.chain(rest)
}

fn streams(rows: &mut Rows, services: &Services) {
    for app in services.media.apps().rows() {
        let row = rows.add(app.label.clone(), None, false);

        row.quiet = app.stream.is_none();
        // An unknown level steps from full, where apps start by default.
        let percent = app.percent().unwrap_or(100).min(100) as u8;
        row.kind = Kind::Level(LevelTarget::App(app.id), percent, app.muted);
        if app.percent().is_none() {
            row.note = "not known yet".into();
        }
    }
}

fn percent(endpoint: &panel_media::Endpoint) -> u8 {
    endpoint.percent().min(100) as u8
}

/// Networks strongest first, with signal bars, a lock on secured ones and a check on the
/// connected one.
fn wifi(rows: &mut Rows, services: &Services) {
    let Some(network) = services.system.network() else {
        return;
    };

    if !network.wifi_enabled {
        rows.text("Wi-Fi is off");
        return;
    }

    let active = network.active_wifi();

    let mut points: Vec<_> = network.access_points().collect();

    points.sort_by_key(|ap| std::cmp::Reverse(ap.strength));

    for ap in points {
        let known = ap.open || network.saved_profile(&ap).is_some();

        let action = if known {
            Action::Network(ap.path.to_owned())
        } else {
            Action::Secure(ap.path.to_owned())
        };
        let connected = active.as_ref().is_some_and(|point| point.path == ap.path);
        let row = rows.add(ap.ssid().to_string(), Some(action), connected);

        row.icon = Some(IconKind::wifi(ap.strength));
        row.secured = !ap.open;
    }
}

fn ethernet(rows: &mut Rows, services: &Services) {
    let Some(link) = services
        .system
        .network()
        .and_then(|network| network.ethernet())
    else {
        return;
    };

    let state = if link.connected {
        "Connected"
    } else {
        "Disconnected"
    };

    rows.reading("Interface", link.interface.to_owned());
    rows.reading("State", state).active = link.connected;

    if !link.connected {
        return;
    }

    if let Some(address) = &link.address {
        rows.reading("IPv4", address.to_string());
    }

    if let Some(gateway) = link.gateway {
        rows.reading("Gateway", gateway.to_string());
    }

    if !link.dns.is_empty() {
        rows.reading("DNS", link.dns.join(", "));
    }

    if let Some(speed) = link.speed {
        rows.reading("Speed", format_speed(speed));
    }
}

fn vpn(rows: &mut Rows, services: &Services) {
    let Some(network) = services.system.network() else {
        return;
    };

    for vpn in network.vpns() {
        let action = Some(Action::Vpn(vpn.path.to_owned()));

        rows.add(vpn.name, action, vpn.active.is_some());
    }
}

fn bluetooth(rows: &mut Rows, services: &Services) {
    let Some(adapter) = services.system.bluetooth() else {
        return;
    };

    if !adapter.powered {
        rows.text("Bluetooth is off");
        return;
    }

    let discovery = if adapter.discovering {
        "Stop discovery"
    } else {
        "Start discovery"
    };
    rows.section("Devices");

    for device in adapter.devices() {
        let action = match (device.connected, device.paired) {
            (true, _) => DeviceAction::Disconnect,
            (false, true) => DeviceAction::Connect,
            (false, false) => DeviceAction::Pair,
        };

        let row = rows.add(
            device.name,
            Some(Action::Bluetooth(device.path.to_owned(), action)),
            device.connected,
        );
        row.icon = Some(match device.icon {
            Some("audio-headset" | "audio-headphones") => IconKind::Headphones,
            Some("input-keyboard") => IconKind::Keyboard,
            _ => IconKind::Bluetooth,
        });

        if device.paired {
            let trust = if device.trusted { "Untrust" } else { "Trust" };
            rows.add(
                trust,
                Some(Action::Bluetooth(
                    device.path.to_owned(),
                    DeviceAction::Trust(!device.trusted),
                )),
                false,
            );
        }
    }

    rows.add(
        discovery,
        Some(Action::Discovery(!adapter.discovering)),
        false,
    );
}

/// Link speed in Mb/s as `100 Mb/s` or `2.5 Gb/s`.
fn format_speed(megabits: u32) -> String {
    if megabits < 1000 {
        return format!("{megabits} Mb/s");
    }

    if megabits.is_multiple_of(1000) {
        return format!("{} Gb/s", megabits / 1000);
    }

    format!("{:.1} Gb/s", f64::from(megabits) / 1000.)
}

#[test]
fn a_level_set_with_the_volume_keys_shows_the_same_percent() {
    // 35 % as `stilra-osd` writes it: 22,937.6 rounded down.
    let sink = panel_media::Endpoint {
        volume: vec![22_937; 2],
        ..Default::default()
    };
    assert_eq!(percent(&sink), 35);
}
