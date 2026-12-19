//! Which senders may name files for the daemon to open.
//!
//! The daemon reads `image-path`, an absolute `app_icon` and `sound-file` with its own
//! privileges. A path is honored only when its sender is an unconfined process of this user:
//! same uid, same mount namespace and same root directory, so it could open the file itself.
//! Sandboxed or foreign senders must send `image-data` or an icon name instead.

use std::{collections::HashMap, io, os::unix::fs::MetadataExt, time::Duration};
use stilra_dbus::{Connection, Message, Value, wait_reply};

/// Local dbus-daemon answers GetConnectionCredentials in <1ms; cap wait tightly
/// so a stalled bus cannot freeze the notification daemon main loop for 500ms.
const TIMEOUT_NS: u64 = Duration::from_millis(50).as_nanos() as u64;
const MAX_CACHED: usize = 256;

/// Process identity of a bus connection, from `GetConnectionCredentials`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Peer {
    pub pid: u32,
    pub uid: u32,
}

type Resolver = Box<dyn FnMut(&str) -> Option<Peer> + Send>;

/// Resolves and remembers sender identities. Looks them up on a private connection, so
/// messages on the service connection are never held back.
#[derive(Default)]
pub struct Peers {
    resolver: Option<Resolver>,
    link: Option<Connection>,
    trusted: HashMap<String, bool>,
}

impl Peers {
    /// Replaces the bus lookup, for fixtures that run without a bus.
    pub fn resolve_with(&mut self, resolver: impl FnMut(&str) -> Option<Peer> + Send + 'static) {
        self.resolver = Some(Box::new(resolver));
        self.trusted.clear();
    }

    /// Whether files named by the unique bus name `sender` may be opened by the daemon.
    pub(crate) fn may_name_files(&mut self, sender: &str) -> bool {
        if let Some(&known) = self.trusted.get(sender) {
            return known;
        }

        let trusted = self.peer(sender).is_some_and(shares_files);

        if self.trusted.len() >= MAX_CACHED {
            self.trusted.clear();
        }

        self.trusted.insert(sender.to_owned(), trusted);
        trusted
    }

    fn peer(&mut self, sender: &str) -> Option<Peer> {
        if let Some(resolver) = &mut self.resolver {
            return resolver(sender);
        }

        if self.link.is_none() {
            self.link = Connection::session().ok();
        }

        let link = self.link.as_mut()?;
        let request = Message::bus(
            "GetConnectionCredentials",
            vec![Value::String(sender.into())],
        );
        let reply = wait_reply(link, request, TIMEOUT_NS, |serial, messages| {
            messages
                .into_iter()
                .find(|message| message.reply_serial == Some(serial))
        });

        match reply {
            Ok(reply) => credentials(&reply),
            Err(_) => {
                self.link = None;
                None
            }
        }
    }
}

/// Whether the call asks the daemon to open a file.
pub(crate) fn names_path(hints: &std::collections::BTreeMap<&str, &Value>, icon: &str) -> bool {
    ["image-path", "image_path", "sound-file"]
        .iter()
        .filter_map(|hint| match hints.get(hint) {
            Some(Value::String(value)) => Some(value.as_str()),
            _ => None,
        })
        .chain([icon])
        .any(|value| crate::local_path(value).is_some())
}

fn credentials(reply: &Message) -> Option<Peer> {
    let [fields] = reply.body.as_slice() else {
        return None;
    };
    let fields = fields.as_dict_sv().ok()?;

    match (fields.get("ProcessID")?, fields.get("UnixUserID")?) {
        (Value::U32(pid), Value::U32(uid)) => Some(Peer {
            pid: *pid,
            uid: *uid,
        }),
        _ => None,
    }
}

/// Same user, mount namespace and root as this process; false when any check fails.
fn shares_files(peer: Peer) -> bool {
    let same = |own: &str, theirs: String| -> io::Result<bool> {
        let (own, theirs) = (std::fs::metadata(own)?, std::fs::metadata(theirs)?);
        Ok((own.dev(), own.ino()) == (theirs.dev(), theirs.ino()))
    };
    let Ok(own) = std::fs::metadata("/proc/self") else {
        return false;
    };
    let pid = peer.pid;

    peer.uid == own.uid()
        && same("/proc/self/ns/mnt", format!("/proc/{pid}/ns/mnt")).unwrap_or(false)
        && same("/", format!("/proc/{pid}/root")).unwrap_or(false)
}

#[cfg(test)]
mod tests;
