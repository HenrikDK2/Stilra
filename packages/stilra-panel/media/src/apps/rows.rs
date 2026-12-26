//! The rows of the application list, in an order that holds while the list is open.

use super::Apps;
use super::owner::{Processes, borrowed_name, owner, program};
use crate::Audio;
use stilra_pulse::{AppClient, Entry, Identity, Kept, app_entry, volume_percent, volume_raw};

/// Most rows; a longer list helps nobody and bounds what hostile clients cost.
pub(super) const MAX_ROWS: usize = 64;

/// Row identity while the list is open: the application and which of its streams.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Slot(pub String, usize);

/// One line of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppRow {
    /// Stays with the app when it starts or stops playing.
    pub id: u32,
    pub label: String,
    /// Empty while the level of a silent app is not known.
    pub volume: Vec<u32>,
    pub muted: bool,
    /// Index of the stream it controls; `None` while the app is silent.
    pub stream: Option<u32>,
    pub(super) slot: Slot,
    /// Names for the server while silent.
    pub(super) app: Identity,
    /// Lists left that must not undo the level shown.
    pub(super) stale: u8,
}

impl AppRow {
    fn follows(&self, old: &Self) -> bool {
        match (self.stream, old.stream) {
            (Some(current), Some(previous)) => current == previous && self.slot.0 == old.slot.0,
            _ => self.slot == old.slot,
        }
    }

    /// The loudest channel in whole percent, as the sliders show it. `None` while unknown.
    pub fn percent(&self) -> Option<u16> {
        self.volume.iter().copied().max().map(volume_percent)
    }
}

/// The desktop's own sounds, and event sounds, which have their own setting. Both last a moment.
pub(super) fn event_sound(app: &Identity) -> bool {
    app.own_sound
        || matches!(
            app.role.as_deref(),
            Some("event" | "notification" | "Notification")
        )
}

fn label_of(app: &Identity, fallback: &str) -> String {
    if borrowed_name(app)
        && let Some(binary) = &app.binary
    {
        return binary
            .trim_start_matches('.')
            .trim_end_matches("-wrapped")
            .to_owned();
    }

    app.name.clone().unwrap_or_else(|| fallback.to_owned())
}

fn entry_of(app: &Identity) -> Option<String> {
    let named = || app_entry(app.id.as_deref(), app.name.as_deref());

    app.entry.clone().or_else(named)
}

impl Apps {
    pub(super) fn rebuild(&mut self, audio: &Audio, processes: &impl Processes) -> bool {
        if !self.open {
            return false;
        }

        let mut rows = self.playing(audio, processes);
        self.add_silent(audio, processes, &mut rows);
        let known = std::mem::take(&mut self.rows);

        if known.is_empty() {
            let order = |row: &AppRow| (row.stream.is_none(), row.label.to_lowercase());
            rows.sort_by_key(order);
        } else {
            // Whoever starts or stops stays in place; new apps follow at the end.
            let place = |row: &AppRow| known.iter().position(|old| row.follows(old));
            rows.sort_by_key(|row| place(row).unwrap_or(usize::MAX));
        }
        rows.truncate(MAX_ROWS);

        for row in &mut rows {
            match known.iter().find(|old| row.follows(old)) {
                Some(old) => {
                    row.id = old.id;
                    let same = row.volume == old.volume && row.muted == old.muted;
                    if !same && old.stale > 0 {
                        row.volume.clone_from(&old.volume);
                        row.muted = old.muted;
                        row.stale = old.stale - 1;
                    }
                }
                None => {
                    self.next_id = self.next_id.wrapping_add(1);
                    row.id = self.next_id;
                }
            }
        }

        let changed = rows != known;
        self.rows = rows;

        changed
    }

    /// One row per stream. The first stream of an app takes the app's own row.
    fn playing(&self, audio: &Audio, processes: &impl Processes) -> Vec<AppRow> {
        let mut rows: Vec<AppRow> = vec![];

        for stream in &audio.streams {
            if event_sound(&stream.app) || rows.len() >= MAX_ROWS {
                continue;
            }

            let (key, label) = match owner(&stream.app, &self.running, processes) {
                Some(index) => {
                    let app = &self.running[index];
                    (app.key.clone(), app.label.clone())
                }
                None => (
                    key_of(&stream.app, &stream.name),
                    label_of(&stream.app, &stream.name),
                ),
            };
            let nth = rows.iter().filter(|row| row.slot.0 == key).count();
            let mut row = AppRow {
                id: 0,
                label,
                volume: stream.volume.clone(),
                muted: stream.muted,
                stream: Some(stream.index),
                slot: Slot(key, nth),
                app: stream.app.clone(),
                stale: 0,
            };

            // PipeWire lists the stream before its level.
            if stream.unsettled
                && let Some(shown) = self.rows.iter().find(|old| row.follows(old))
            {
                row.volume.clone_from(&shown.volume);
                row.muted = shown.muted;
            }
            rows.push(row);
        }

        rows
    }

    fn add_silent(&self, audio: &Audio, processes: &impl Processes, rows: &mut Vec<AppRow>) {
        for (index, app) in self.running.iter().enumerate() {
            if rows.len() >= MAX_ROWS {
                return;
            }
            if rows.iter().any(|row| row.slot.0 == app.key) {
                continue;
            }

            let mine =
                |identity: &Identity| owner(identity, &self.running, processes) == Some(index);
            let known = self.memory.apps.iter().find(|known| mine(known));
            // What an app calls itself matters only until it played once.
            let client = known.is_none().then(|| {
                let mut clients = audio.clients.iter();
                clients.find(|client| mine(&client.app))
            });
            let client = client.flatten();

            if !app.plays && known.is_none() && client.is_none() {
                continue;
            }

            let identity = known.cloned().unwrap_or_else(|| {
                let client = client.map(|client| client.app.clone()).unwrap_or_default();
                Identity {
                    name: client.name.or_else(|| Some(app.label.clone())),
                    entry: None,
                    ..client
                }
            });
            rows.push(self.silent(audio, app.key.clone(), app.label.clone(), identity));
        }

        // A player without window, tray item or media controls, such as a music server.
        for client in &audio.clients {
            if rows.len() >= MAX_ROWS {
                return;
            }

            // Few clients ever played, so the cheap question comes first.
            let known = self.memory.apps.iter().find(|app| same_app(app, client));
            let Some(known) = known else { continue };
            let key = key_of(known, "");

            if rows.iter().any(|row| row.slot.0 == key)
                || owner(&client.app, &self.running, processes).is_some()
            {
                continue;
            }

            let label = label_of(known, &key);
            rows.push(self.silent(audio, key, label, known.clone()));
        }
    }

    /// The row of an app without a stream, with the level its next one starts with.
    fn silent(&self, audio: &Audio, key: String, label: String, app: Identity) -> AppRow {
        let entry = entry_of(&app);
        let app = Identity { entry, ..app };
        let chosen = self
            .choices
            .iter()
            .find(|choice| choice.app.key == key)
            .filter(|choice| choice.kept != Some(Kept::Yes))
            .map(|choice| (choice.volume.clone(), choice.muted));
        let stored = || {
            let entries = audio.entries.as_ref().filter(|_| !audio.session_managed)?;
            let named = |entry: &&Entry| Some(&entry.name) == app.entry.as_ref();
            // Without an entry the app starts at full level.
            Some(entries.iter().find(named).map_or_else(
                || (vec![volume_raw(100)], false),
                |entry| match entry.volume.as_slice() {
                    [] => (vec![volume_raw(100)], entry.muted),
                    volume => (volume.to_vec(), entry.muted),
                },
            ))
        };
        let seen = || {
            let level = self.levels.get(app.entry.as_ref()?)?;
            Some((level.volume.clone(), level.muted))
        };
        let (volume, muted) = chosen.or_else(stored).or_else(seen).unwrap_or_default();

        AppRow {
            id: 0,
            label,
            volume,
            muted,
            stream: None,
            slot: Slot(key, 0),
            app,
            stale: 0,
        }
    }
}

/// Identity of an app that nothing but its sound speaks for.
fn key_of(app: &Identity, fallback: &str) -> String {
    let named = if borrowed_name(app) {
        app.binary.as_deref().map(program)
    } else {
        app.name.clone().or_else(|| app.entry.clone())
    };

    format!("sound:{}", named.as_deref().unwrap_or(fallback))
}

fn same_app(known: &Identity, client: &AppClient) -> bool {
    let client = &client.app;

    client.name.is_some() && known.name == client.name && known.binary == client.binary
}

#[cfg(test)]
mod tests;
