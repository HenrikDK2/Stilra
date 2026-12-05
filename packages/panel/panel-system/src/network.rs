use crate::{System, unavailable};
use std::io;
use stilra_dbus::Connection;

pub use stilra_network::{AccessPoint, Ethernet, Snapshot as Network, Vpn};

impl System {
    pub fn network(&self) -> Option<Network<'_>> {
        self.network.as_ref()?.current()
    }

    pub fn toggle_wifi(&mut self) -> io::Result<()> {
        self.with_network(stilra_network::Network::toggle_wifi)
    }

    pub fn request_scan(&mut self) -> io::Result<()> {
        self.with_network(stilra_network::Network::request_scan)
    }

    pub fn connect(&mut self, access_point: &str) -> io::Result<()> {
        self.with_network(|network, bus| network.activate(bus, access_point))
    }

    pub fn connect_secured(&mut self, access_point: &str, password: &str) -> io::Result<()> {
        self.with_network(|network, bus| network.connect_secured(bus, access_point, password))
    }

    pub fn toggle_vpn(&mut self, path: &str) -> io::Result<()> {
        self.with_network(|network, bus| network.toggle_vpn(bus, path))
    }

    pub fn toggle_ethernet(&mut self) -> io::Result<()> {
        self.with_network(stilra_network::Network::toggle_ethernet)
    }

    fn with_network(
        &mut self,
        action: impl FnOnce(&mut stilra_network::Network, &mut Connection) -> io::Result<()>,
    ) -> io::Result<()> {
        let network = self.network.as_mut().ok_or_else(unavailable)?;
        let bus = self.bus.as_mut().ok_or_else(unavailable)?;

        action(network, bus)
    }
}
