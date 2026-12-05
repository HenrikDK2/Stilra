//! Detail list rows built from the service snapshots, one function per control.

use super::{Action, Row};
use crate::{popup::Control, services::Services};

/// Collects rows for one detail list.
#[derive(Default)]
struct Rows(Vec<Row>);

impl Rows {
    fn add(&mut self, label: String, action: Option<Action>, active: bool) {
        self.0.push(Row {
            label,
            action,
            active,
        });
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

fn volume(rows: &mut Rows, services: &Services) {
    let audio = services.media.audio();

    for sink in &audio.outputs {
        rows.add(
            sink.label.clone(),
            Some(Action::Output(sink.name.clone())),
            audio.default_name.as_ref() == Some(&sink.name),
        );
    }
}

fn wifi(rows: &mut Rows, services: &Services) {
    let Some(network) = services.system.network() else {
        return;
    };

    let active = network.active_wifi();

    let mut points: Vec<_> = network.access_points().collect();

    // Strongest first.
    points.sort_by_key(|ap| std::cmp::Reverse(ap.strength));

    for ap in points {
        let ssid: Vec<_> = ap.ssid().collect();
        let action = (ap.open || network.saved_profile(&ap).is_some())
            .then(|| Action::Network(ap.path.to_owned()))
            .or_else(|| Some(Action::Secure(ap.path.to_owned())));

        rows.add(
            String::from_utf8_lossy(&ssid).into_owned(),
            action,
            active.as_ref().is_some_and(|point| point.path == ap.path),
        );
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

    rows.add(format!("Interface: {}", link.interface), None, false);
    rows.add(format!("State: {state}"), None, link.connected);

    if let Some(address) = &link.address {
        rows.add(format!("IPv4: {address}"), None, false);
    }

    if let Some(gateway) = link.gateway {
        rows.add(format!("Gateway: {gateway}"), None, false);
    }

    if !link.dns.is_empty() {
        rows.add(format!("DNS: {}", link.dns.join(", ")), None, false);
    }

    if let Some(speed) = link.speed {
        rows.add(format!("Speed: {}", format_speed(speed)), None, false);
    }

    if let Some(mac) = link.mac {
        rows.add(format!("MAC: {mac}"), None, false);
    }
}

fn vpn(rows: &mut Rows, services: &Services) {
    let Some(network) = services.system.network() else {
        return;
    };

    for vpn in network.vpns() {
        rows.add(
            vpn.name.to_owned(),
            Some(Action::Vpn(vpn.path.to_owned())),
            vpn.active.is_some(),
        );
    }
}

fn bluetooth(rows: &mut Rows, services: &Services) {
    let Some(adapter) = services.system.bluetooth() else {
        return;
    };

    for name in adapter.connected_devices() {
        rows.add(name.to_owned(), None, true);
    }
}

fn notifications(rows: &mut Rows, services: &Services) {
    let notifications = services.media.notifications();

    for entry in notifications.history().iter().filter(|entry| entry.open) {
        rows.add(entry.summary.clone(), None, false);

        if !entry.body.is_empty() {
            rows.add(entry.body.clone(), None, false);
        }

        for action in &entry.actions {
            let command = if action.key == "inline-reply" {
                Action::Reply(entry.id)
            } else {
                Action::Notify(entry.id, action.key.clone())
            };

            rows.add(action.label.clone(), Some(command), false);
        }

        rows.add("Mark read".into(), Some(Action::Dismiss(entry.id)), false);
    }

    let open = notifications
        .history()
        .iter()
        .filter(|entry| entry.open)
        .count();

    if open > 1 {
        rows.add("Clear all".into(), Some(Action::ClearAll), false);
    }

    rows.add(
        "Do not disturb".into(),
        Some(Action::Dnd(!notifications.dnd())),
        notifications.dnd(),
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
