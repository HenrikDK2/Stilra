//! When and from where devices last tried a share, for owners' views.
//! Display only: nothing here changes a decision, and failures are ignored.
use std::{cell::OnceCell, collections::BTreeSet, net::IpAddr, path::Path};
use stilra_os::AtomicWrite;
use stilra_samba_admin::{
    devices::{self, Bans, Device},
    known,
};

fn read(path: &str) -> Option<Vec<u8>> {
    match stilra_sys::fs::read_regular_limited(Path::new(path), 1 << 20) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Vec::new()),
        Err(_) => None,
    }
}

/// Pinned, waiting and banned devices keep their names when the record
/// is full of strangers.
fn kept() -> BTreeSet<Device> {
    let pins = |path| {
        read(path)
            .and_then(|bytes| devices::decode_pins(&bytes))
            .unwrap_or_default()
    };
    let bans = read(devices::BANS)
        .and_then(|bytes| Bans::decode(&bytes))
        .unwrap_or_default();
    let mut kept: BTreeSet<Device> = [pins(devices::PINS), pins(devices::WAITING)]
        .iter()
        .flat_map(|p| p.values().flatten().copied())
        .collect();
    kept.extend(bans.banned.iter().filter_map(|e| Device::parse(&e.key)));
    kept
}

/// The caller holds the pins lock. `Some(true)` when the record changed.
pub fn record(device: Device, address: IpAddr) -> Option<bool> {
    let mut seen = known::decode(&read(known::KNOWN)?).unwrap_or_default();
    let protected = OnceCell::new();
    let keep = |d: &Device| protected.get_or_init(kept).contains(d);
    if !known::saw(&mut seen, device, address, devices::now(), keep) {
        return Some(false);
    }
    let text = known::encode(&seen)?;
    AtomicWrite::private(known::KNOWN)
        .write(text.as_bytes())
        .ok()?;
    Some(true)
}
