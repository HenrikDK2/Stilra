//! Reading a connection's fingerprint and completing a trusted entry with it.
use std::{io, net::IpAddr, path::Path};
use stilra_network::ActiveConnection;
use stilra_os::AtomicWrite;
use stilra_samba_admin::{
    Network,
    fingerprint::{Anchor, Fingerprint, Router, stable},
    trust, view,
};

use super::react::with_lock;

pub(super) fn fingerprint(connection: &ActiveConnection) -> Fingerprint {
    let routers = connection.gateways.iter().take(2).map(|gateway| Router {
        ip: gateway.ip,
        mac: gateway.mac.map(|mac| mac.0),
    });
    let prefixes = connection
        .prefixes
        .iter()
        .map(|prefix| (prefix.network(), prefix.bits()))
        .filter(|(ip, _)| stable(*ip) && !matches!(ip, IpAddr::V4(v4) if v4.is_link_local()));
    Fingerprint {
        routers: routers.collect(),
        dhcp: connection.dhcp_server,
        prefixes: prefixes.take(16).collect(),
        lldp: connection.lldp.clone(),
    }
}

/// Complete `network`'s entry for `owner`, unless the owner changed it meanwhile.
pub(super) fn record(
    owner: u32,
    network: &Network,
    seen: Fingerprint,
    anchor: Anchor,
) -> io::Result<()> {
    with_lock(|| {
        let path = trust::path(owner);
        let bytes = stilra_sys::fs::read_regular_limited(Path::new(&path), 1 << 20)?;
        let mut list = trust::decode(&bytes).ok_or(io::ErrorKind::InvalidData)?;
        let Some(entry) = list
            .iter_mut()
            .find(|e| &e.network == network && e.seen.is_none())
        else {
            return Ok(());
        };
        entry.seen = Some((seen, anchor));
        let text = trust::encode(&list).ok_or(io::ErrorKind::InvalidData)?;
        AtomicWrite::private(&path).write(text.as_bytes())?;
        view::publish()
    })
}
