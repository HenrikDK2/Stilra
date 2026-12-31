//! Screen cast grants: random ids that let an app skip the picker.
//!
//! The frontend owns tokens and app lifetime; this store only maps a grant id
//! and app key to a selection. Permanent grants also live in the grants file;
//! session grants live in memory, so a portal restart forgets them.
mod file;
pub(crate) use file::{Escaped, decode_lines, encode, fields, state_file, write_atomic};
pub use wm_portal_picker::source;

use source::Selection;
use std::{
    collections::BTreeMap,
    io::{self, Read},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use stilra_dbus::Value;
use stilra_log::StallGuard;

/// restore_data vendor and version this portal writes and accepts.
const VENDOR: &str = "wm";
const VERSION: u32 = 2;
const ID_BYTES: usize = 16;

/// ScreenCast persist_mode values above 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Persist {
    /// persist_mode 1: while the app runs; portal memory only.
    Session = 1,
    /// persist_mode 2: until revoked; also written to the grants file.
    Permanent = 2,
}

impl Persist {
    pub fn from_mode(mode: u32) -> Option<Self> {
        match mode {
            1 => Some(Self::Session),
            2.. => Some(Self::Permanent),
            0 => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Grant {
    pub app_key: String,
    pub selection: Selection,
    pub persist: Persist,
    /// Unix seconds of the last restore or creation.
    pub last_used: u64,
}

/// A stored grant's id and the ids of the entries it replaced.
pub struct Added {
    pub id: String,
    pub replaced: Vec<String>,
}

/// All live grants keyed by id.
pub struct Grants {
    entries: BTreeMap<String, Grant>,
    path: Option<PathBuf>,
    /// The grants file exists but could not be used; saving would destroy it.
    rejected: bool,
}

impl Grants {
    #[cfg(test)]
    pub(crate) fn in_memory() -> Self {
        Self {
            entries: BTreeMap::new(),
            path: None,
            rejected: false,
        }
    }

    pub fn load() -> Self {
        let path = file::default_path();
        let loaded = path.as_deref().map_or(Some(Vec::new()), file::load);
        let rejected = loaded.is_none();

        Self {
            entries: loaded.unwrap_or_default().into_iter().collect(),
            path,
            rejected,
        }
    }

    /// The live grant for `id`, only when it belongs to `app_key`.
    pub fn find(&self, id: &str, app_key: &str) -> Option<&Grant> {
        self.entries
            .get(id)
            .filter(|grant| !app_key.is_empty() && grant.app_key == app_key)
    }

    /// Stores a new grant under a fresh random id. Entries with the same app
    /// key and selection are dropped: a re-pick replaces, never piles up.
    /// `None` (logged) when no id can be drawn, a permanent selection has no
    /// grants file form or the file cannot be saved; nothing changes and the
    /// caller answers persist_mode 0.
    pub fn add(&mut self, grant: Grant) -> Option<Added> {
        let permanent = grant.persist == Persist::Permanent;

        if permanent && !grant.selection.round_trips() {
            stilra_log::warn!(
                "app",
                "wm-portal: {} cannot be stored",
                grant.selection.source
            );
            return None;
        }

        let id = match self.unused_id() {
            Ok(id) => id,
            Err(error) => {
                stilra_log::warn!("app", "wm-portal: no grant id: {error}");
                return None;
            }
        };

        let replaced_ids: Vec<String> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.app_key == grant.app_key)
            .filter(|(_, entry)| entry.selection == grant.selection)
            .map(|(id, _)| id.clone())
            .collect();

        let replaced: Vec<(String, Grant)> = replaced_ids
            .iter()
            .filter_map(|id| self.entries.remove_entry(id))
            .collect();

        let needs_save = permanent
            || replaced
                .iter()
                .any(|(_, entry)| entry.persist == Persist::Permanent);

        self.entries.insert(id.clone(), grant);

        if needs_save && !self.save() {
            self.entries.remove(&id);
            self.entries.extend(replaced);
            return None;
        }

        Some(Added {
            id,
            replaced: replaced_ids,
        })
    }

    fn unused_id(&self) -> io::Result<String> {
        let mut id = random_id()?;

        while self.entries.contains_key(&id) {
            id = random_id()?;
        }

        Ok(id)
    }

    /// Refreshes last-used time and persist mode after a restore. False when
    /// the grant is gone (revoked meanwhile). A failed save is logged; the
    /// grant stays live in memory.
    pub fn touch(&mut self, id: &str, persist: Persist) -> bool {
        let Some(grant) = self.entries.get_mut(id) else {
            return false;
        };

        let was_permanent = grant.persist == Persist::Permanent;

        // A restore with a lower persist_mode answers the app lower; it never
        // downgrades the stored grant, which `save` would then drop.
        grant.persist = grant.persist.max(persist);
        grant.last_used = now();

        if was_permanent || persist == Persist::Permanent {
            self.save();
        }

        true
    }

    /// Deletes a grant; returns it so the caller can clean PermissionStore.
    /// A failed save is logged; the grant is gone from memory regardless.
    pub fn remove(&mut self, id: &str) -> Option<Grant> {
        let removed = self.entries.remove(id);

        if removed
            .as_ref()
            .is_some_and(|grant| grant.persist == Persist::Permanent)
        {
            self.save();
        }

        removed
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &Grant)> {
        self.entries.iter()
    }

    /// Writes the grants file; false (logged) when that failed.
    fn save(&self) -> bool {
        let _stall = StallGuard::start("portal", "grants save", 16);
        let Some(path) = &self.path else {
            return true;
        };

        if self.rejected {
            stilra_log::warn!(
                "app",
                "wm-portal: not overwriting unusable {}",
                path.display()
            );
            return false;
        }

        let saved = file::save(path, self.entries.iter());

        if let Err(error) = &saved {
            stilra_log::warn!("app", "wm-portal: cannot save {}: {error}", path.display());
        }

        saved.is_ok()
    }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// 32 lowercase hex digits from 128 kernel random bits.
fn random_id() -> io::Result<String> {
    random_hex(ID_BYTES)
}

/// `count` kernel random bytes as lowercase hex.
pub fn random_hex(count: usize) -> io::Result<String> {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";

    let mut source = std::fs::File::open("/dev/urandom")?;
    let mut hex = String::with_capacity(count * 2);
    let mut bytes = [0; 32];
    let mut left = count;

    while left > 0 {
        let chunk = &mut bytes[..left.min(32)];
        source.read_exact(chunk)?;

        for byte in &*chunk {
            hex.push(char::from(DIGITS[usize::from(byte >> 4)]));
            hex.push(char::from(DIGITS[usize::from(byte & 15)]));
        }

        left -= chunk.len();
    }

    Ok(hex)
}

pub fn valid_id(id: &str) -> bool {
    id.len() == ID_BYTES * 2
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// `("wm", 2, {grant, label})` for the Start results.
pub fn restore_data(id: &str, label: &str) -> Value {
    let hints = Value::dict_sv([
        ("grant".into(), Value::String(id.into())),
        ("label".into(), Value::String(label.into())),
    ]);

    Value::Struct(vec![
        Value::String(VENDOR.into()),
        Value::U32(VERSION),
        Value::Variant(Box::new(hints)),
    ])
}

/// The grant id inside SelectSources restore_data, when vendor, version and
/// id format match. Anything else means: show the picker.
pub fn restore_id(restore_data: &Value) -> Option<String> {
    let Value::Struct(fields) = restore_data else {
        return None;
    };

    let [
        Value::String(vendor),
        Value::U32(version),
        Value::Variant(data),
    ] = &fields[..]
    else {
        return None;
    };

    if vendor != VENDOR || *version != VERSION {
        return None;
    }

    let hints = data.as_dict_sv().ok()?;

    let Some(Value::String(id)) = hints.get("grant") else {
        return None;
    };

    valid_id(id).then(|| id.clone())
}

#[cfg(test)]
mod tests {
    use super::{
        Grant, Grants, Persist,
        source::{Options, Selection, Source},
    };

    #[test]
    fn restoring_a_permanent_grant_never_lowers_it() {
        let grant = Grant {
            app_key: "app".into(),
            selection: Selection {
                source: Source::Output {
                    name: "DP-1".into(),
                },
                options: Options::default(),
            },
            persist: Persist::Permanent,
            last_used: 0,
        };

        let mut grants = Grants {
            entries: [("id".to_owned(), grant)].into(),
            path: None,
            rejected: false,
        };

        assert!(grants.touch("id", Persist::Session));
        assert_eq!(grants.entries["id"].persist, Persist::Permanent);
    }
}
