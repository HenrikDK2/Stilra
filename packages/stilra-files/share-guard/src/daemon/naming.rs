//! New and newly pinned devices: name LAN devices once by the name they
//! announce, remember it for the owner's view and tell the owner about new
//! ones.
use std::{io, path::Path};
use stilra_os::AtomicWrite;
use stilra_samba_admin::{
    devices::{self, Device},
    known::{self, KnownDevices},
    view,
};
use stilra_share_guard::{
    defense::Source,
    limits,
    notice::{self, Notice},
};

use super::state::{Guard, Pending};
use crate::tools;

fn read_known() -> KnownDevices {
    stilra_sys::fs::read_regular_limited(Path::new(known::KNOWN), 1 << 20)
        .ok()
        .and_then(|bytes| known::decode(&bytes))
        .unwrap_or_default()
}

/// Store an announced name under the connection check's lock.
fn remember(device: Device, name: &str) -> io::Result<()> {
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(Path::new(devices::PINS).with_file_name("lock"))?;
    lock.lock()?;
    let mut list = read_known();
    let entry = list.entry(device).or_default();
    if entry.name.as_deref() == Some(name) {
        return Ok(());
    }
    entry.name = Some(name.into());
    let text = known::encode(&list).ok_or(io::ErrorKind::InvalidData)?;
    AtomicWrite::private(known::KNOWN).write(text.as_bytes())?;
    drop(lock);
    view::publish()
}

/// A device that tried to sign in, for the owners' views.
pub(super) fn sighted(source: Source) {
    let Ok(lock) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(Path::new(devices::PINS).with_file_name("lock"))
    else {
        return;
    };
    if lock.lock().is_err() {
        return;
    }
    let changed = crate::sighting::record(source.device, source.ip) == Some(true);
    drop(lock);
    if changed && let Err(error) = view::publish() {
        stilra_log::warn!(
            "naming",
            error = error,
            "owner view publish failed after sighting"
        );
    }
}

impl Guard {
    /// `notify` for a refused new device; a first pinned device is only named.
    pub fn new_device(&mut self, account: &str, source: Source, notify: bool) {
        let Some(person) = self.person(account).cloned() else {
            return;
        };
        // A waiting device retries: tell the owner once per while.
        let now = devices::now();
        self.told
            .retain(|_, at| now.saturating_sub(*at) < limits::NOTICE_SECS);
        if self.told.len() >= limits::TRACKED_SOURCES {
            self.told.clear();
        }
        let key = (account.to_string(), source.device);
        if notify && self.told.insert(key, now).is_some() {
            return;
        }
        let pending = Pending {
            owner: person.owner,
            person: person.name,
            account: account.into(),
            source,
            notify,
        };
        let named = read_known()
            .get(&source.device)
            .and_then(|k| k.name.clone());
        if !matches!(source.device, Device::Mac(_)) || named.is_some() {
            self.tell(pending, named.as_deref());
            return;
        }
        let ip = source.ip;
        let lookup = move || {
            stilra_announce::Lookup::system()
                .name(ip)
                .map(|(name, _)| name)
        };
        if let Err(failed) = self.names.run(pending, lookup, || None) {
            let text = format!("no name lookup: {failed}");
            tools::journal("stilra-share-guard", &text, &[]);
        }
    }

    /// Names that LAN lookups found, or did not.
    pub fn names_ready(&mut self) -> io::Result<()> {
        for (pending, name) in self.names.answers()? {
            if let Some(name) = name.as_deref()
                && remember(pending.source.device, name).is_err()
            {
                tools::journal("stilra-share-guard", "couldn't keep a device name", &[]);
            }
            self.tell(pending, name.as_deref());
        }
        Ok(())
    }

    fn tell(&mut self, pending: Pending, announced: Option<&str>) {
        if !pending.notify {
            return;
        }
        let device = pending.source.device;
        let text = Notice::new_device(
            &pending.person,
            &pending.account,
            device,
            &notice::device_name(device, announced),
            &pending.source.ip.to_string(),
        );
        self.notify(pending.owner, &text);
    }
}
