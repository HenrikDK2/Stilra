//! Reading a connection's fingerprint and completing a trusted entry with it.
use std::{io, net::IpAddr, path::Path};
use stilra_network_api::ActiveConnection;
use stilra_os::AtomicWrite;
use stilra_samba_admin::{
    Network,
    fingerprint::{Anchor, Fingerprint, Router, stable},
    trust, view,
};

use super::react::with_lock;
use stilra_samba_admin::devices::now;

/// Drop `owner`'s just-trusted entries that no live connection in `live` can
/// still record: their connection ended, they expired, or they were never
/// bound. Unreadable trust is left alone.
pub(super) fn forget_pending(owner: u32, live: &[String]) -> io::Result<()> {
    with_lock(|| {
        let path = trust::path(owner);
        let bytes = stilra_sys::fs::read_regular_limited(Path::new(&path), 1 << 20)?;
        let mut list = trust::decode(&bytes).ok_or(io::ErrorKind::InvalidData)?;
        let before = list.len();
        let at = now();
        list.retain(|e| !stale(e, live, at));
        if list.len() == before {
            return Ok(());
        }
        let text = trust::encode(&list).ok_or(io::ErrorKind::InvalidData)?;
        AtomicWrite::private(&path).write(text.as_bytes())?;
        view::publish()
    })
}

/// A just-trusted entry that no connection in `live` may complete.
pub(super) fn stale(entry: &trust::Trusted, live: &[String], at: u64) -> bool {
    entry.pending && entry.seen.is_none() && !live.iter().any(|path| entry.open_to(path, at))
}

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
/// A just-trusted entry completes only from the active connection it was
/// trusted on, and only while its grant is fresh.
pub(super) fn record(
    owner: u32,
    network: &Network,
    seen: Fingerprint,
    anchor: Anchor,
    connection: &str,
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
        if entry.pending && !entry.open_to(connection, now()) {
            return Ok(());
        }
        entry.seen = Some((seen, anchor));
        let text = trust::encode(&list).ok_or(io::ErrorKind::InvalidData)?;
        AtomicWrite::private(&path).write(text.as_bytes())?;
        view::publish()
    })
}
