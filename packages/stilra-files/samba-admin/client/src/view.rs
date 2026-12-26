//! What one owner may read: their people, those people's pinned and waiting
//! devices with what is known about them, the bans they can see, their
//! private networks and, while something is shared, the networks this
//! computer is on. Root keeps the
//! whole state in root-only files and republishes every owner's view after a
//! change, as a file in a root-owned directory that only that owner can open.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};
use stilra_json::{Dict, Style, Value, dumps, parse};
use stilra_os_api::AtomicWrite;

use super::{
    Export,
    attempt::{self, Attempt},
    devices::{self, Bans, Entry, Pins},
    known::{self, KnownDevices},
    people::{self, Person},
    reach::{self, Reachable},
    runtime::Runtime,
    trust::{self, Trusted},
};

pub const OWNERS: &str = "/var/lib/stilra-samba/owners";
const LIMIT: u64 = 1 << 20;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct View {
    pub people: Vec<Person>,
    pub pins: Pins,
    pub waiting: Pins,
    pub banned: Vec<Entry>,
    pub private: Vec<Trusted>,
    /// Names and last sightings of the devices in `pins`, `waiting` and
    /// `banned`.
    pub devices: KnownDevices,
    /// `None` while nothing is shared: the guard is not running. Each
    /// network lists only this owner's shares.
    pub networks: Option<Vec<Reachable>>,
    /// Whether this owner lists a share, and whether Samba and the guard
    /// really run for it.
    pub shared: bool,
    pub runtime: Runtime,
    /// The latest connection to each of this owner's shares.
    pub attempts: Vec<Attempt>,
}

/// Everything root knows. Only root reads and writes these files.
#[derive(Clone, Debug, Default)]
pub struct State {
    pub people: Vec<Person>,
    pub pins: Pins,
    pub waiting: Pins,
    pub bans: Bans,
    pub trusted: BTreeMap<u32, Vec<Trusted>>,
    pub known: KnownDevices,
    pub networks: Option<Vec<Reachable>>,
    /// Share name to owner UID.
    pub shares: BTreeMap<String, u32>,
    pub runtime: Runtime,
    pub attempts: Vec<Attempt>,
}

pub fn path(uid: u32) -> PathBuf {
    Path::new(OWNERS).join(format!("{uid}.json"))
}

impl View {
    pub fn of(owner: u32, state: &State) -> Self {
        let people: Vec<Person> = state
            .people
            .iter()
            .filter(|p| p.owner == owner)
            .cloned()
            .collect();
        let theirs = |pins: &Pins| -> Pins {
            pins.iter()
                .filter(|(account, _)| people.iter().any(|p| &&p.account == account))
                .map(|(account, list)| (account.clone(), list.clone()))
                .collect()
        };
        let (pins, waiting) = (theirs(&state.pins), theirs(&state.waiting));
        let banned: Vec<Entry> = state
            .bans
            .banned
            .iter()
            .filter(|e| e.visible_to(owner))
            .cloned()
            .collect();
        let devices = pins
            .values()
            .chain(waiting.values())
            .flatten()
            .copied()
            .chain(banned.iter().filter_map(|e| devices::Device::parse(&e.key)))
            .filter_map(|d| Some((d, state.known.get(&d)?.clone())))
            .collect();
        let networks = state.networks.as_ref().map(|list| {
            let mut list = list.clone();
            for network in &mut list {
                network
                    .shares
                    .retain(|s| state.shares.get(s) == Some(&owner));
            }
            list
        });
        Self {
            shared: state.shares.values().any(|uid| *uid == owner),
            runtime: state.runtime,
            attempts: state
                .attempts
                .iter()
                .filter(|a| a.owner == owner)
                .cloned()
                .collect(),
            pins,
            waiting,
            devices,
            networks,
            banned,
            private: state.trusted.get(&owner).cloned().unwrap_or_default(),
            people,
        }
    }

    pub fn encode(&self) -> Option<String> {
        let mut root = Dict::new();
        root.insert("people", people::to_value(&self.people)?);
        root.insert("pins", devices::pins_value(&self.pins)?);
        root.insert("waiting", devices::pins_value(&self.waiting)?);
        root.insert("banned", devices::rows(&self.banned));
        root.insert("private", trust::to_value(&self.private)?);
        root.insert("devices", known::to_value(&self.devices)?);
        if let Some(networks) = &self.networks {
            root.insert("networks", reach::to_value(networks)?);
        }
        root.insert("attempts", attempt::to_value(&self.attempts));
        root.insert("runtime", self.runtime.to_value(self.shared));
        Some(dumps(&Value::Dict(root), Style::Indent) + "\n")
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let root = parse(bytes).ok()?;
        let (shared, runtime) = Runtime::from_value(root.get("runtime"))?;
        Some(Self {
            shared,
            runtime,
            attempts: attempt::from_value(root.get("attempts"))?,
            people: people::from_value(root.get("people"))?,
            pins: devices::pins_from(root.get("pins"))?,
            waiting: devices::pins_from(root.get("waiting"))?,
            banned: devices::entries(root.get("banned"))?,
            private: trust::from_value(root.get("private"))?,
            devices: known::from_value(root.get("devices"))?,
            networks: match root.get("networks") {
                Value::Null => None,
                list => Some(reach::from_value(list)?),
            },
        })
    }
}

fn root_read(path: &Path) -> io::Result<Vec<u8>> {
    match stilra_sys::fs::read_regular_limited(path, LIMIT) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        other => other,
    }
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn uids(directory: &str) -> impl Iterator<Item = u32> {
    fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            entry
                .file_name()
                .to_str()?
                .strip_suffix(".json")?
                .parse()
                .ok()
        })
}

/// Root only: the full state from its files.
pub fn load() -> io::Result<State> {
    let mut trusted = BTreeMap::new();
    for uid in uids(trust::NETWORKS) {
        let list = trusted_networks(&root_read(&trust::path(uid))?)?;
        trusted.insert(uid, list);
    }
    let networks = stilra_sys::fs::read_regular_limited(Path::new(reach::REACH), LIMIT)
        .ok()
        .and_then(|bytes| reach::decode(&bytes));
    Ok(State {
        attempts: attempt::decode(&root_read(Path::new(attempt::ATTEMPTS))?).unwrap_or_default(),
        runtime: super::runtime::measure(networks.is_some()),
        people: super::people()?,
        pins: devices::decode_pins(&root_read(Path::new(devices::PINS))?).ok_or_else(invalid)?,
        waiting: waiting_devices(&root_read(Path::new(devices::WAITING))?)?,
        bans: Bans::decode(&root_read(Path::new(devices::BANS))?).ok_or_else(invalid)?,
        trusted,
        known: known_devices(&root_read(Path::new(known::KNOWN))?)?,
        networks,
        shares: super::exports()?
            .iter()
            .filter_map(|e: &Export| Some((e.name.clone(), super::uid_of(&e.owner)?)))
            .collect(),
    })
}

/// Every owner who needs a published view: existing view files, people,
/// trusted networks, bans, and share-only owners.
pub fn owners_for(existing: impl IntoIterator<Item = u32>, state: &State) -> BTreeSet<u32> {
    let mut owners: BTreeSet<u32> = existing.into_iter().collect();
    owners.extend(state.people.iter().map(|p| p.owner));
    owners.extend(state.trusted.keys().copied());
    owners.extend(state.bans.banned.iter().filter_map(|e| e.owner));
    owners.extend(state.shares.values().copied());
    owners
}

/// Root only: rewrite every owner's view that changed. Owners are everyone
/// with shares, people, private networks or Blocks, and everyone with a view already.
/// Publishers take turns, so the last one always writes the newest state.
pub fn publish() -> io::Result<()> {
    fs::create_dir_all(OWNERS)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(Path::new(OWNERS).join("lock"))?;
    lock.lock()?;
    let state = load()?;
    for owner in owners_for(uids(OWNERS), &state) {
        let text = View::of(owner, &state).encode().ok_or_else(invalid)?;
        install(owner, &text)?;
    }
    Ok(())
}

/// Owned by the owner so only they can open it, in a directory only root
/// writes. Root never reads it back.
fn install(owner: u32, text: &str) -> io::Result<()> {
    let target = path(owner);
    if current(&target, owner, text) {
        return Ok(());
    }
    AtomicWrite::new(&target).mode(0o400).write_with(|file| {
        std::os::unix::fs::fchown(&*file, Some(owner), None)?;
        file.set_permissions(fs::Permissions::from_mode(0o400))?;
        file.write_all(text.as_bytes())
    })
}

/// Whether `target` already holds `text` for `owner`. The owner controls the
/// file's size, so it is never read past [`LIMIT`] and a larger one is stale.
fn current(target: &Path, owner: u32, text: &str) -> bool {
    fs::symlink_metadata(target).is_ok_and(|meta| {
        meta.is_file()
            && meta.uid() == owner
            && meta.mode() & 0o7777 == 0o400
            && meta.len() <= LIMIT
            && stilra_sys::fs::read_regular_limited(target, LIMIT)
                .is_ok_and(|old| old == text.as_bytes())
    })
}

/// The caller's own view. Nothing published yet means nobody yet.
pub fn read(uid: u32) -> io::Result<View> {
    for directory in Path::new(OWNERS).ancestors() {
        let meta = fs::symlink_metadata(directory)?;
        if !meta.is_dir() || meta.uid() != 0 || meta.mode() & 0o022 != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }

    let file = match stilra_sys::fs::open_regular(&path(uid)) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(View::default()),
        Err(e) => return Err(e),
    };
    let meta = file.metadata()?;
    if meta.uid() != uid || meta.nlink() != 1 || meta.len() > LIMIT {
        return Err(io::ErrorKind::PermissionDenied.into());
    }

    let mut bytes = Vec::new();
    io::Read::read_to_end(&mut io::Read::take(file, LIMIT), &mut bytes)?;
    View::decode(&bytes).ok_or_else(invalid)
}

#[cfg(test)]
mod tests;

fn waiting_devices(bytes: &[u8]) -> io::Result<devices::Pins> {
    devices::decode_pins(bytes).ok_or_else(invalid)
}

#[test]
fn invalid_waiting_devices_cannot_publish_an_empty_view() {
    assert!(waiting_devices(b"").unwrap().is_empty());
    assert!(waiting_devices(b"damaged").is_err());
}

fn trusted_networks(bytes: &[u8]) -> io::Result<Vec<trust::Trusted>> {
    trust::decode(bytes).ok_or_else(invalid)
}

fn known_devices(bytes: &[u8]) -> io::Result<known::KnownDevices> {
    known::decode(bytes).ok_or_else(invalid)
}

#[test]
fn corrupt_network_or_sighting_state_cannot_publish_empty_lists() {
    assert!(trusted_networks(b"broken").is_err());
    assert!(known_devices(b"broken").is_err());
    assert!(known_devices(b"").unwrap().is_empty());
    assert!(trusted_networks(br#"{"private":[]}"#).unwrap().is_empty());
}
