//! What the guard reads back from the root-owned files.
use std::io;
use stilra_samba_admin::devices::{self, Bans, Device};

/// `None` when the bans exist but cannot be read: never treat that as none.
pub fn read_bans() -> Option<Bans> {
    match std::fs::read(devices::BANS) {
        Ok(bytes) => Bans::decode(&bytes),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Some(Bans::default()),
        Err(_) => None,
    }
}

/// Every device pinned for any account.
pub fn pinned() -> std::collections::BTreeSet<Device> {
    let bytes = stilra_sys::fs::read_regular_limited(std::path::Path::new(devices::PINS), 1 << 20);
    let pins = bytes.ok().and_then(|b| devices::decode_pins(&b));
    pins.into_iter()
        .flatten()
        .flat_map(|(_, list)| list)
        .collect()
}
