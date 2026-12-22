//! Who is connected to the sound server and who plays, followed only while someone looks.

use super::{
    APPLICATION_BINARY_KEY, APPLICATION_ICON_KEY, APPLICATION_ID_KEY, APPLICATION_NAME_KEY,
    APPLICATION_PID_KEY, Client, MEDIA_ROLE_KEY, OWN_SOUND_KEY, RESTORE_KEY, SUBSCRIBE,
    SUBSCRIBE_MASK, restore,
    wire::{Fields, number},
};
use std::io;

pub(super) const CLIENTS: u32 = 28;
const CLIENT: u32 = 27;
const EVENT_REMOVED: u32 = 0x20;
const SUBSCRIBE_CLIENTS: u32 = 1 << 5;

/// Longest name kept; the server passes on whatever an app sends.
pub(super) const NAME_BYTES: usize = 256;
/// Most clients kept. A desktop has some dozens.
const MAX_CLIENTS: usize = 512;

/// The properties by which a stream or client names its application. Every field is what the
/// app claims, cut to one bounded line without control characters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    pub name: Option<String>,
    pub icon: Option<String>,
    pub binary: Option<String>,
    /// `application.id`, usually a desktop file ID.
    pub id: Option<String>,
    /// Process as the app sees it; a sandboxed app reports the number inside its sandbox.
    pub pid: Option<u32>,
    pub role: Option<String>,
    /// Name of the server's stored level for this stream, see [`crate::Entry`].
    pub entry: Option<String>,
    /// A sound of the desktop itself.
    pub own_sound: bool,
    /// The client that owns a stream.
    pub client: Option<u32>,
}

impl Identity {
    pub(super) fn read(&mut self, key: &str, value: Option<&str>) {
        let field = match key {
            APPLICATION_NAME_KEY => &mut self.name,
            APPLICATION_ICON_KEY => &mut self.icon,
            APPLICATION_BINARY_KEY => &mut self.binary,
            APPLICATION_ID_KEY => &mut self.id,
            MEDIA_ROLE_KEY => &mut self.role,
            RESTORE_KEY => {
                // A shortened entry name would address another entry.
                self.entry = value
                    .filter(|name| restore::usable(name))
                    .map(str::to_owned);
                return;
            }
            OWN_SOUND_KEY => {
                self.own_sound = true;
                return;
            }
            APPLICATION_PID_KEY => {
                self.pid = value.and_then(|pid| pid.parse().ok());
                return;
            }
            _ => return,
        };
        *field = value.map(line).filter(|text| !text.is_empty());
    }

    /// PipeWire names the entry by media role, as PulseAudio does. Its session manager goes by
    /// role for notification sounds only and otherwise by application, and it is the one that
    /// keeps the level.
    pub(super) fn stored_by_session(&mut self) {
        if self.role.as_deref() != Some("event") {
            let entry = app_entry(self.id.as_deref(), self.name.as_deref());
            self.entry = entry
                .filter(|name| restore::usable(name))
                .or(self.entry.take());
        }
    }

    pub(super) fn on_client(mut self, client: u32) -> Self {
        self.client = (client != u32::MAX).then_some(client);
        self
    }
}

/// Entry name of an application's own name or ID.
pub fn app_entry(id: Option<&str>, name: Option<&str>) -> Option<String> {
    let by_id = id.map(|id| ("id", id));
    let (kind, value) = by_id.or(name.map(|name| ("name", name)))?;

    Some(format!("sink-input-by-application-{kind}:{value}"))
}

/// `text` as one line of at most [`NAME_BYTES`].
fn line(text: &str) -> String {
    text[..text.floor_char_boundary(NAME_BYTES)]
        .chars()
        .map(|letter| if letter.is_control() { ' ' } else { letter })
        .collect::<String>()
        .trim()
        .to_owned()
}

/// A program connected to the sound server, playing or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppClient {
    pub index: u32,
    pub app: Identity,
}

/// How this server takes the level of an app without a stream.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Server {
    /// The stream restore extension writes the entry.
    #[default]
    Pulse,
    /// The session manager stores what streams had; it ignores extension writes.
    PipeWire,
}

impl Server {
    pub fn named(package: &str) -> Self {
        if package.contains("PipeWire") {
            Self::PipeWire
        } else {
            Self::Pulse
        }
    }
}

/// What the client follows for the application list.
#[derive(Default)]
pub(super) struct Watch {
    wanted: bool,
    pub server: Server,
    /// The server refused to list its entries: it runs without the extension.
    pub no_entries: bool,
}

impl Watch {
    pub fn on(&self) -> bool {
        self.wanted
    }
}

/// Requests whose refusal leaves the rest of the connection working.
pub(super) fn optional(request: u32) -> bool {
    matches!(
        request,
        CLIENTS | CLIENT | restore::EXTENSION | restore::READ_ENTRIES
    )
}

impl Client {
    /// Follows clients and stored levels while `on`. Off, the subscription is the one the
    /// panel always holds, so an app that starts or stops causes no wakeup here.
    pub fn watch_apps(&mut self, on: bool) -> io::Result<()> {
        if self.apps.wanted == on {
            return Ok(());
        }

        self.apps.wanted = on;

        if !on {
            self.snapshot.clients = vec![];
            self.snapshot.entries = None;
        }

        if !self.snapshot.available {
            // The handshake subscribes and asks with the current wish.
            return Ok(());
        }

        self.subscribe()?;
        if !on {
            self.follow_entries(false)?;
        }
        self.query_apps()
    }

    pub(super) fn subscribe(&mut self) -> io::Result<()> {
        let clients = if self.apps.wanted {
            SUBSCRIBE_CLIENTS
        } else {
            0
        };
        let mut mask = vec![];
        number(&mut mask, SUBSCRIBE_MASK | clients);

        self.request(SUBSCRIBE, &mask)
    }

    /// Reads the one client an event names, or drops it. True when the list changed now.
    pub(super) fn client_event(&mut self, event: u32, index: u32) -> io::Result<bool> {
        if event & EVENT_REMOVED != 0 {
            let before = self.snapshot.clients.len();
            self.snapshot.clients.retain(|client| client.index != index);
            return Ok(self.snapshot.clients.len() != before);
        }

        let mut args = vec![];
        number(&mut args, index);

        self.request(CLIENT, &args).map(|()| false)
    }

    pub(super) fn query_apps(&mut self) -> io::Result<()> {
        if !self.apps.wanted {
            return Ok(());
        }

        self.request(CLIENTS, &[])?;
        self.follow_entries(true)?;
        self.read_entries()
    }

    /// Applies an optional reply; `None` when the server refused the request.
    pub(super) fn optional_reply(
        &mut self,
        request: u32,
        fields: Option<&mut Fields>,
    ) -> io::Result<bool> {
        match (request, fields) {
            (CLIENTS, Some(fields)) if self.apps.wanted => {
                self.snapshot.clients = clients(fields)?;
                Ok(true)
            }
            (CLIENT, Some(fields)) if self.apps.wanted => {
                let known = &mut self.snapshot.clients;
                for client in clients(fields)? {
                    let place = known.iter().position(|old| old.index == client.index);
                    match place {
                        Some(place) => known[place] = client,
                        None if known.len() < MAX_CLIENTS => known.push(client),
                        None => {}
                    }
                }
                Ok(true)
            }
            (restore::READ_ENTRIES, fields) if self.apps.wanted => {
                self.apps.no_entries = fields.is_none();
                self.snapshot.entries = Some(match fields {
                    Some(fields) => restore::entries(fields)?,
                    None => vec![],
                });
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

fn clients(fields: &mut Fields) -> io::Result<Vec<AppClient>> {
    let mut list = vec![];

    while !fields.0.is_empty() {
        let index = fields.num()?;
        fields.text()?;
        // Owner module and driver.
        fields.num()?;
        fields.text()?;
        let app = fields.app_properties()?;

        if list.len() < MAX_CLIENTS {
            list.push(AppClient { index, app });
        }
    }

    Ok(list)
}

#[cfg(test)]
mod tests;
