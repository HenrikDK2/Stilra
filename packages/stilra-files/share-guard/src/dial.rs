//! `dial HOST PORT INTERFACE`: ssh's proxy command for router proofs. It
//! connects through that one interface only (`SO_BINDTODEVICE`; a host
//! `ADDRESS%scope` is read as its address) and hands the connected socket to
//! ssh as a passed descriptor, so no route through another interface can
//! carry the handshake.
use std::{io, net::IpAddr, os::fd::AsFd, time::Duration};

pub fn run(host: &str, port: &str, interface: &str) -> bool {
    dial(host, port, interface).is_ok()
}

fn dial(host: &str, port: &str, interface: &str) -> io::Result<()> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidInput);
    let address = host.split('%').next().unwrap_or_default();
    let ip: IpAddr = address.parse().map_err(|_| invalid())?;
    let port: u16 = port.parse().map_err(|_| invalid())?;
    let stream = stilra_sys_net::dial::connect_on(ip, port, interface, Duration::from_secs(2))?;
    stilra_sys::ancillary::send(io::stdout().as_fd(), &[0], &[stream.as_fd()])?;
    Ok(())
}
