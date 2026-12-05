//! Detail list rows built from the service snapshots, one function per control.

use super::{Action, Kind, Row};
use crate::{popup::Control, services::Services};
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
            app_icon: None,
            secured: false,
            note: "",
        });

        self.0.last_mut().unwrap()
    }

    fn section(&mut self, label: &str) {
        self.add(label, None, false).kind = Kind::Section;
    }

    fn text(&mut self, label: impl Into<String>) {
        self.add(label, None, false).kind = Kind::Text;
    }
}

/// The rows of the detail list for `control`.
pub(super) fn snapshot(control: Option<Control>, services: &Services) -> Vec<Row> {
    let mut rows = Rows::default();

    match control {
        Some(Control::Volume) => volume(&mut rows, services),
        Some(Control::Wifi) => wifi(&mut rows, services),
        Some(Control::Ethernet) => ethernet(&mut rows, services),
        Some(Control::Vpn) => vpn(&mut rows, services),
        Some(Control::Bluetooth) => bluetooth(&mut rows, services),
        Some(Control::Notifications) => notifications(&mut rows, services),
        _ => {}
    }

    rows.0
}

/// Outputs, then one volume slider per playing application.
fn volume(rows: &mut Rows, services: &Services) {
    let audio = services.media.audio();

    for sink in &audio.outputs {
        let default = audio.default_name.as_ref() == Some(&sink.name);
        let action = Some(Action::Output(sink.name.clone()));

        rows.add(sink.label.clone(), action, default).icon = Some(IconKind::Speaker);
    }

    if audio.streams.is_empty() {
        return;
    }

    rows.section("Applications");

    for stream in &audio.streams {
        let level = stream.volume.iter().copied().max().unwrap_or(0);
        let percent = (u64::from(level) * 100 / 65536).min(100) as u8;

        let row = rows.add(stream.label.clone(), None, false);

        row.kind = Kind::Level(stream.index, percent, stream.muted);
        row.app_icon = Some(stream.icon.clone().unwrap_or_else(|| stream.label.clone()));
    }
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
        let ssid: Vec<_> = ap.ssid().collect();
        let known = ap.open || network.saved_profile(&ap).is_some();

        let action = if known {
            Action::Network(ap.path.to_owned())
        } else {
            Action::Secure(ap.path.to_owned())
        };
        let connected = active.as_ref().is_some_and(|point| point.path == ap.path);
        let row = rows.add(String::from_utf8_lossy(&ssid), Some(action), connected);

        row.icon = Some(IconKind::Wifi(ap.strength.min(100).div_ceil(34)));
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
        "Cable unplugged"
    };

    rows.text(format!("Interface: {}", link.interface));
    rows.text(format!("State: {state}"));

    if let Some(address) = &link.address {
        rows.text(format!("IPv4: {address}"));
    }

    if let Some(gateway) = link.gateway {
        rows.text(format!("Gateway: {gateway}"));
    }

    if !link.dns.is_empty() {
        rows.text(format!("DNS: {}", link.dns.join(", ")));
    }

    if let Some(speed) = link.speed {
        rows.text(format!("Speed: {}", format_speed(speed)));
    }

    if let Some(mac) = link.mac {
        rows.text(format!("MAC: {mac}"));
    }
}

fn vpn(rows: &mut Rows, services: &Services) {
    let Some(network) = services.system.network() else {
        return;
    };

    for vpn in network.vpns() {
        let action = Some(Action::Vpn(vpn.path.to_owned()));

        rows.add(vpn.name, action, vpn.active.is_some()).icon = Some(IconKind::Vpn);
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

    for name in adapter.connected_devices() {
        let row = rows.add(name, None, true);

        row.icon = Some(IconKind::Bluetooth);
        row.note = "Connected";
    }
}

/// Open entries: summary, body, actions and Mark read; Clear all below two or more.
fn notifications(rows: &mut Rows, services: &Services) {
    let notifications = services.media.notifications();
    let open = || notifications.history().iter().filter(|entry| entry.open);

    for entry in open() {
        rows.add(entry.summary.clone(), None, false).icon = Some(IconKind::Bell);

        if !entry.body.is_empty() {
            rows.text(entry.body.clone());
        }

        for action in &entry.actions {
            let command = if action.key == "inline-reply" {
                Action::Reply(entry.id)
            } else {
                Action::Notify(entry.id, action.key.clone())
            };

            rows.add(action.label.clone(), Some(command), false);
        }

        rows.add("Mark read", Some(Action::Dismiss(entry.id)), false);
    }

    if open().count() > 1 {
        rows.add("Clear all", Some(Action::ClearAll), false);
    }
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
