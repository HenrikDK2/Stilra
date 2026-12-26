//! The application list of the sound card: who plays, and who could.
//!
//! An app without a stream keeps its row while it runs. A level set there goes to the sound
//! server for the app's next stream once the slider is let go: PulseAudio takes it as an entry
//! (`stilra_pulse::Client::set_silent`), a PipeWire session manager through
//! `stilra_pulse::Session`. Where the server did not confirm it, or the app plays under
//! another name than expected, the panel applies the choice once to the first stream. A level
//! the app sets itself stands.

mod choices;
mod memory;
mod owner;
mod rows;

pub use owner::Running;
pub use rows::AppRow;

use crate::Audio;
use memory::Memory;
use owner::{Proc, Processes};
use rows::event_sound;
use std::collections::{HashMap, HashSet};
use stilra_pulse::{Identity, Kept, scaled};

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
    /// None until a request leaves the panel.
    kept: Option<Kept>,
}

/// A level to set on a stream that just appeared.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Fix {
    pub index: u32,
    pub volume: Vec<u32>,
    pub mute: Option<bool>,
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
    unsent: HashSet<u32>,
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
            unsent: HashSet::new(),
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

        for stream in &audio.streams {
            if event_sound(&stream.app) {
                continue;
            }

            // perf-ok: a desktop plays some streams at once; a scan beats building an index
            let fresh = !self.seen.contains(&stream.index);
            let fix = fresh.then(|| self.choice_for(stream, processes)).flatten();

            if fresh {
                self.memory.learn(&stream.app);
            }
            if let Some(fix) = fix {
                fixes.push(fix);
            } else if !stream.unsettled {
                self.note(&stream.app, &stream.volume, stream.muted);
            }
        }

        self.seen = audio.streams.iter().map(|stream| stream.index).collect();

        self.memory.save();

        if self.open {
            self.rebuild(audio, processes);
            for fix in &fixes {
                if let Some(row) = self.row_of_stream(fix.index) {
                    if !fix.volume.is_empty() {
                        row.volume.clone_from(&fix.volume);
                    }
                    if let Some(mute) = fix.mute {
                        row.muted = mute;
                    }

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
            .find(|choice| choice.entry == app.entry && choice.kept == Some(Kept::No));

        if let Some(choice) = chosen {
            choice.kept = Some(Kept::Yes);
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

        self.unsent.insert(id);
        // Also for a stream that starts before the slider is let go.
        self.choose(id);

        Some(Change::Silent)
    }
}

#[cfg(test)]
mod tests;
