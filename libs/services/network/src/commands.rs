use super::{Link, NM, Network, Pending, ROOT, WIFI, unavailable};
use std::io;
use stilra_dbus::{Connection, Type, Value};

impl Pending {
    pub(super) fn toggle(
        link: Link,
        active: Option<&str>,
        profile: &str,
        device: &str,
    ) -> (&'static str, Vec<Value>, Self) {
        if let Some(active) = active {
            (
                "DeactivateConnection",
                vec![Value::Path(active.into())],
                Self::Disconnect(link, active.into()),
            )
        } else {
            (
                "ActivateConnection",
                vec![
                    Value::Path(profile.into()),
                    Value::Path(device.into()),
                    Value::Path("/".into()),
                ],
                Self::Activate(link),
            )
        }
    }
}

impl Network {
    pub fn toggle_wifi(&mut self, bus: &mut Connection) -> io::Result<()> {
        let enabled = !self.current().ok_or_else(unavailable)?.wifi_enabled;
        let msg = stilra_dbus::Proxy::new(ROOT, NM).set(
            self.owner()?,
            "WirelessEnabled",
            Value::Bool(enabled),
        );

        self.pending.call(bus, msg, Pending::Command)
    }

    pub fn request_scan(&mut self, bus: &mut Connection) -> io::Result<()> {
        let (device, _) = self
            .mirror
            .objects()
            .all(WIFI)
            .next()
            .ok_or_else(unavailable)?;
        let msg = stilra_dbus::Proxy::new(device, WIFI).call(
            self.owner()?,
            "RequestScan",
            vec![Value::dict_sv([])],
        );

        self.pending.call(bus, msg, Pending::Command)
    }

    /// Connects to `access_point` with its saved profile, or as an open network.
    pub fn activate(&mut self, bus: &mut Connection, access_point: &str) -> io::Result<()> {
        self.connect_with(bus, access_point, None)
    }

    /// Connects to a secured `access_point` that has no saved profile, creating one
    /// that stores `password` as its WPA key.
    pub fn connect_secured(
        &mut self,
        bus: &mut Connection,
        access_point: &str,
        password: &str,
    ) -> io::Result<()> {
        self.connect_with(bus, access_point, Some(password))
    }

    fn connect_with(
        &mut self,
        bus: &mut Connection,
        access_point: &str,
        password: Option<&str>,
    ) -> io::Result<()> {
        let network = self.current().ok_or_else(unavailable)?;
        let point = network.ap(access_point).ok_or_else(unavailable)?;
        let (device, _) = network
            .objects
            .all(WIFI)
            .find(|(_, device)| {
                device
                    .paths("AccessPoints")
                    .any(|path| path == access_point)
            })
            .ok_or_else(unavailable)?;
        let (member, first) = if let Some(profile) = network.saved_profile(&point) {
            ("ActivateConnection", Value::Path(profile.into()))
        } else if point.open {
            ("AddAndActivateConnection", settings(None)?)
        } else if let Some(password) = password {
            ("AddAndActivateConnection", settings(Some(password))?)
        } else {
            return Err(io::Error::other(
                "secured access point needs a saved profile or a password",
            ));
        };
        let msg = stilra_dbus::Proxy::new(ROOT, NM).call(
            self.owner()?,
            member,
            vec![
                first,
                Value::Path(device.into()),
                Value::Path(access_point.into()),
            ],
        );

        self.pending
            .call(bus, msg, Pending::Activate(Link::Internet))
    }

    /// Bring a VPN profile up unless it is already active.
    pub fn connect_vpn(&mut self, bus: &mut Connection, path: &str) -> io::Result<()> {
        let network = self.current().ok_or_else(unavailable)?;

        if network
            .vpns()
            .any(|vpn| vpn.path == path && vpn.active.is_some())
        {
            return Ok(());
        }

        self.toggle_vpn(bus, path)
    }

    pub fn toggle_vpn(&mut self, bus: &mut Connection, path: &str) -> io::Result<()> {
        let network = self.current().ok_or_else(unavailable)?;
        let vpn = network
            .vpns()
            .find(|vpn| vpn.path == path)
            .ok_or_else(unavailable)?;
        let (member, body, command) = Pending::toggle(Link::Vpn, vpn.active, path, "/");
        let msg = stilra_dbus::Proxy::new(ROOT, NM).call(self.owner()?, member, body);
        self.pending.call(bus, msg, command)
    }
}

/// Connection settings (`a{sa{sv}}`) for a new profile: empty for an open network,
/// or a WPA key for a secured one. NetworkManager fills in the rest from the access point.
fn settings(password: Option<&str>) -> io::Result<Value> {
    let Type::Array(entry) = Type::parse("a{sa{sv}}")?.remove(0) else {
        unreachable!()
    };

    let Some(password) = password else {
        return Ok(Value::Array(*entry, vec![]));
    };

    let security = Value::dict_sv([
        ("key-mgmt".into(), Value::String("wpa-psk".into())),
        ("psk".into(), Value::String(password.into())),
    ]);
    let section = Value::Entry(
        Box::new(Value::String("802-11-wireless-security".into())),
        Box::new(security),
    );

    Ok(Value::Array(*entry, vec![section]))
}
