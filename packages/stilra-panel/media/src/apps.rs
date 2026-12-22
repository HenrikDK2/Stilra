//! The application list of the sound card: who plays, and who could.
//!
//! An app without a stream keeps its row while it runs. A level set there goes to the sound
//! server for the app's next stream once the slider is let go: PulseAudio takes it as an entry
//! (`stilra_pulse::Client::set_silent`), a PipeWire session manager through
//! `stilra_pulse::Session`. Where the server did not confirm it, or the app plays under
//! another name than expected, the panel applies the choice once to the first stream. A level
//! the app sets itself stands.

mod memory;
mod owner;
mod rows;

pub use owner::Running;
pub use rows::AppRow;

use crate::{Audio, Endpoint};
use memory::Memory;
use owner::{Proc, Processes, owner};
use rows::event_sound;
use std::collections::HashMap;
use stilra_pulse::{Identity, Kept, scaled, spread};

/// Most choices that wait for a first stream.
const MAX_CHOICES: usize = 32;
/// Most levels noted in this run.
const MAX_LEVELS: usize = 512;
/// Lists that may still show the level from before a write.
const STALE_LISTS: u8 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Level {
    volume: Vec<u32>,
    muted: bool,
}

/// A level set while the app was silent.
struct Choice {
    app: Running,
    entry: Option<String>,
    volume: Vec<u32>,
    muted: bool,
    kept: Kept,
}

/// A level to set on a stream that just appeared.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Fix {
    pub index: u32,
    pub volume: Vec<u32>,
    pub muted: bool,
}

/// A level for the server to keep.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Silent {
    pub app: Identity,
    pub volume: Vec<u32>,
    pub muted: bool,
}

/// What a change of a row asks of the server.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Stream(u32),
    /// Nothing yet: see [`Apps::unsent`].
    Silent,
}

pub struct Apps {
    open: bool,
    running: Vec<Running>,
    rows: Vec<AppRow>,
    choices: Vec<Choice>,
    memory: Memory,
    /// Level the next stream starts with, by entry, as far as this run has seen it.
    levels: HashMap<String, Level>,
    /// Applications whose level was asked for since the list opened.
    asked: Vec<String>,
    /// Rows changed while silent that the server does not know about yet.
    unsent: Vec<u32>,
    /// Streams of the last list.
    seen: Vec<u32>,
    next_id: u32,
}

/// Whether both have the same entry and it names one application, not a role or a title.
fn same_entry(one: Option<&String>, other: Option<&String>) -> bool {
    one.is_some_and(|name| name.starts_with("sink-input-by-application-")) && one == other
}

impl Apps {
    pub(crate) fn new() -> Self {
        Self::with_memory(Memory::load())
    }

    fn with_memory(memory: Memory) -> Self {
        Self {
            open: false,
            running: vec![],
            rows: vec![],
            choices: vec![],
            memory,
            levels: HashMap::new(),
            asked: vec![],
            unsent: vec![],
            seen: vec![],
            next_id: 0,
        }
    }

    pub fn open(&self) -> bool {
        self.open
    }

    pub fn rows(&self) -> &[AppRow] {
        &self.rows
    }

    /// Closing forgets the order, so the next look starts with who plays then.
    pub(crate) fn set_open(&mut self, open: bool) {
        self.open = open;

        if !open {
            self.rows = vec![];
            self.running = vec![];
            self.asked = vec![];
            self.memory.save();
        }
    }

    pub(crate) fn set_running(&mut self, running: Vec<Running>, audio: &Audio) -> bool {
        self.running = running;

        self.rebuild(audio, &Proc)
    }

    /// Takes a new stream list. Returns the levels to set on streams that start.
    pub(crate) fn audio_changed(&mut self, audio: &Audio) -> Vec<Fix> {
        self.follow(audio, &Proc)
    }

    fn follow(&mut self, audio: &Audio, processes: &impl Processes) -> Vec<Fix> {
        let mut fixes = vec![];
        let mut found = false;

        for stream in &audio.streams {
            if event_sound(&stream.app) {
                continue;
            }

            // perf-ok: a desktop plays some streams at once; a scan beats building an index
            let fresh = !self.seen.contains(&stream.index);
            let fix = fresh.then(|| self.choice_for(stream, processes)).flatten();

            if fresh {
                found |= self.memory.learn(&stream.app);
            }
            if let Some(fix) = fix {
                fixes.push(fix);
            } else if !stream.unsettled {
                self.note(&stream.app, &stream.volume, stream.muted);
            }
        }

        self.seen = audio.streams.iter().map(|stream| stream.index).collect();

        if found {
            self.memory.save();
        }

        if self.open {
            self.rebuild(audio, processes);
            for fix in &fixes {
                if let Some(row) = self.row_of_stream(fix.index) {
                    if !fix.volume.is_empty() {
                        row.volume.clone_from(&fix.volume);
                    }
                    row.muted = fix.muted;
                    row.stale = STALE_LISTS;
                }
            }
        }

        fixes
    }

    /// What the server starts the next stream of `app` with.
    fn note(&mut self, app: &Identity, volume: &[u32], muted: bool) {
        let Some(entry) = &app.entry else { return };
        let level = Level {
            volume: volume.to_vec(),
            muted,
        };

        if self.levels.get(entry) != Some(&level)
            && (self.levels.len() < MAX_LEVELS || self.levels.contains_key(entry))
        {
            self.levels.insert(entry.clone(), level);
        }
    }

    /// Silent rows whose level nobody knows, each once while the list is open.
    pub(crate) fn unknown(&mut self) -> Vec<Identity> {
        let mut unknown = vec![];

        for row in &self.rows {
            if row.volume.is_empty()
                && let Some(entry) = &row.app.entry
                // perf-ok: at most a list of rows
                && !self.asked.contains(entry)
            {
                self.asked.push(entry.clone());
                unknown.push(row.app.clone());
            }
        }

        unknown
    }

    /// The session manager told the level it keeps for `app`.
    pub(crate) fn told(&mut self, app: &Identity, volume: &[u32], muted: bool) {
        self.note(app, volume, muted);
    }

    /// The server keeps the level chosen for `app`, so a stream that starts with another one
    /// got it from the app itself.
    pub(crate) fn stored(&mut self, app: &Identity) {
        let chosen = self
            .choices
            .iter_mut()
            .find(|choice| choice.entry == app.entry);

        if let Some(choice) = chosen {
            choice.kept = Kept::Yes;
            let (volume, muted) = (choice.volume.clone(), choice.muted);
            if !volume.is_empty() {
                self.note(app, &volume, muted);
            }
        }
    }

    pub(crate) fn refresh(&mut self, audio: &Audio) -> bool {
        self.rebuild(audio, &Proc)
    }

    fn row_of_stream(&mut self, index: u32) -> Option<&mut AppRow> {
        self.rows.iter_mut().find(|row| row.stream == Some(index))
    }

    /// Uses up the choice made for the app of a new stream. `None` when there was none or the
    /// server took care of it.
    fn choice_for(&mut self, stream: &Endpoint, processes: &impl Processes) -> Option<Fix> {
        if self.choices.is_empty() {
            return None;
        }

        let apps: Vec<Running> = self
            .choices
            .iter()
            .map(|choice| choice.app.clone())
            .collect();
        let place = owner(&stream.app, &apps, processes).or_else(|| {
            self.choices
                .iter()
                .position(|choice| same_entry(choice.entry.as_ref(), stream.app.entry.as_ref()))
        })?;
        let choice = self.choices.remove(place);

        if choice.kept == Kept::Yes && choice.entry == stream.app.entry {
            return None;
        }

        // Without a level only the mute state was chosen.
        let volume: Vec<u32> = match choice.volume.as_slice() {
            [] => vec![],
            chosen => spread(chosen).take(stream.volume.len()).collect(),
        };
        let settled = !stream.unsettled
            && stream.muted == choice.muted
            && volume
                .iter()
                .zip(&stream.volume)
                .all(|(chosen, at)| chosen.abs_diff(*at) <= 1);

        (!settled).then_some(Fix {
            index: stream.index,
            volume,
            muted: choice.muted,
        })
    }

    /// Changes a row: `volume` for its loudest channel, or its mute state.
    pub(crate) fn set(
        &mut self,
        id: u32,
        volume: Option<u32>,
        muted: Option<bool>,
    ) -> Option<Change> {
        let row = self.rows.iter_mut().find(|row| row.id == id)?;

        if let Some(index) = row.stream {
            return Some(Change::Stream(index));
        }

        if let Some(level) = volume {
            row.volume = if row.volume.is_empty() {
                vec![level]
            } else {
                scaled(&row.volume, level)
            };
        }
        row.muted = muted.unwrap_or(row.muted);
        row.stale = STALE_LISTS;

        if !self.unsent.contains(&id) {
            self.unsent.push(id);
        }
        // Also for a stream that starts before the slider is let go.
        self.choose(id, Kept::No);

        Some(Change::Silent)
    }

    /// Levels for the server, once the slider is let go. An app that plays by now already has
    /// its level. Two apps under one name share the entry, so writing it would change both.
    pub(crate) fn unsent(&mut self) -> Vec<Silent> {
        let changed = std::mem::take(&mut self.unsent);
        let rows = self.rows.iter().filter(|row| changed.contains(&row.id));

        rows.filter(|row| row.stream.is_none() && !self.memory.shared(&row.app))
            .map(|row| Silent {
                app: row.app.clone(),
                volume: row.volume.clone(),
                muted: row.muted,
            })
            .collect()
    }

    /// Remembers a choice for the first stream; `kept` is what the server did with it.
    fn choose(&mut self, id: u32, kept: Kept) {
        let Some(row) = self.rows.iter().find(|row| row.id == id) else {
            return;
        };
        let app = self
            .running
            .iter()
            .find(|app| app.key == row.slot.0)
            .cloned()
            .unwrap_or_else(|| Running {
                key: row.slot.0.clone(),
                label: row.label.clone(),
                ..Running::default()
            });

        self.choices.retain(|choice| choice.app.key != app.key);
        if self.choices.len() == MAX_CHOICES {
            self.choices.remove(0);
        }
        self.choices.push(Choice {
            app,
            entry: row.app.entry.clone(),
            volume: row.volume.clone(),
            muted: row.muted,
            kept,
        });
    }
}

#[cfg(test)]
mod tests;
