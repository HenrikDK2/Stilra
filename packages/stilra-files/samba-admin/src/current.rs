//! Which network the computer is on. Trust is only granted to that one: the
//! guard pins whatever it first sees under a new entry.
use std::{io, time::Duration};
use stilra_dbus::Connection;
use stilra_network_client::{ActiveNetworks, Network as Manager};
use stilra_samba_admin::{Error, Network};
use stilra_sys::{event::wait_readable, time::instant};

const LIMIT: Duration = Duration::from_secs(5);

/// NetworkManager's active connections. `Unknown` when it cannot be read.
pub fn read() -> ActiveNetworks {
    snapshot().unwrap_or(ActiveNetworks::Unknown)
}

fn snapshot() -> io::Result<ActiveNetworks> {
    let mut bus = Connection::system()?;
    let mut manager = Manager::attach(&mut bus)?;
    let deadline = instant() + LIMIT;
    loop {
        for mut message in bus.poll_read()? {
            manager.dispatch(&mut bus, &mut message)?;
        }
        let active = manager.active_networks();
        if active != ActiveNetworks::Unknown {
            return Ok(active);
        }
        let left = deadline.saturating_duration_since(instant());
        if left.is_zero() || !wait_readable(std::os::fd::AsFd::as_fd(&bus), left)? {
            return Ok(ActiveNetworks::Unknown);
        }
    }
}

/// `network` must be a fully activated connection right now; returns that
/// active connection's path. An unreadable list refuses, like a profile
/// that is not active.
pub fn permit(network: &Network, active: &ActiveNetworks) -> Result<String, Error> {
    let connections = active.known().ok_or(Error::Unavailable)?;
    // The wanted key is rendered at most once, on the first candidate.
    let wanted = std::cell::OnceCell::new();
    connections
        .iter()
        .filter(|c| c.activated)
        .find(|c| {
            c.identity().is_some_and(|identity| {
                identity.key() == *wanted.get_or_init(|| network.to_string())
            })
        })
        .map(|c| c.path.clone())
        .ok_or(Error::NotConnected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use stilra_network_client::{ActiveConnection, Kind, Ssid, WifiAccess};

    const HOME: &str = "0b8e4a3c-5a4f-4d1e-9a51-6f1e2d3c4b5a";
    const CAFE: &str = "1c8e4a3c-5a4f-4d1e-9a51-6f1e2d3c4b5a";

    fn wifi(uuid: &str, ssid: &str, activated: bool) -> ActiveConnection {
        ActiveConnection {
            path: String::new(),
            uuid: uuid.into(),
            name: ssid.into(),
            kind: Kind::Wifi,
            type_name: "802-11-wireless".into(),
            tunnel: false,
            activated,
            default_route: true,
            interface: Some("wlan0".into()),
            wifi: Some(WifiAccess {
                ssid: Ssid::new(ssid.as_bytes().to_vec()),
                open: false,
            }),
            prefixes: vec![],
            addresses: vec![],
            gateways: vec![],
            dhcp_server: None,
            lldp: None,
        }
    }

    fn net(uuid: &str, hex: &str) -> Network {
        Network::parse(&format!("wifi:{uuid}:{hex}")).unwrap()
    }

    #[test]
    fn only_the_active_profile_may_be_trusted() {
        let active = ActiveNetworks::Known(vec![wifi(HOME, "Home", true)]);
        assert_eq!(permit(&net(HOME, "486f6d65"), &active), Ok(String::new()));
        // Another profile, and the same profile under another SSID.
        assert_eq!(
            permit(&net(CAFE, "486f6d65"), &active),
            Err(Error::NotConnected)
        );
        assert_eq!(
            permit(&net(HOME, "43616665"), &active),
            Err(Error::NotConnected)
        );
        let none = ActiveNetworks::Known(vec![]);
        assert_eq!(
            permit(&net(HOME, "486f6d65"), &none),
            Err(Error::NotConnected)
        );
    }

    #[test]
    fn a_connection_still_activating_is_not_active() {
        let active = ActiveNetworks::Known(vec![wifi(HOME, "Home", false)]);
        assert_eq!(
            permit(&net(HOME, "486f6d65"), &active),
            Err(Error::NotConnected)
        );
    }

    #[test]
    fn an_unreadable_list_refuses() {
        assert_eq!(
            permit(&net(HOME, "486f6d65"), &ActiveNetworks::Unknown),
            Err(Error::Unavailable)
        );
    }
}
