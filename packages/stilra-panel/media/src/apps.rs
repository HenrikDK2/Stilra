//! The application list of the sound card: who plays, and who could.
//!
//! An app without a stream keeps its row while it runs. A level set there goes to the sound
//! server for the app's next stream (`stilra_pulse::Client::set_silent`). Where the server
//! cannot keep it, or the name the app will play under is only a guess, the panel applies the
//! choice once to the first stream. After that the app's own changes stand.

mod memory;
mod owner;
mod rows;

pub use owner::Running;
pub use rows::AppRow;

use crate::{Audio, Endpoint};
use memory::Memory;
use owner::{Proc, Processes, owner};
use rows::event_sound;
use stilra_pulse::{Identity, Kept, scaled, spread};

/// Most choices that wait for a first stream.
const MAX_CHOICES: usize = 32;
/// Lists that may still show the level from before a write.
const STALE_LISTS: u8 = 3;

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
    Silent(Silent),
}

pub struct Apps {
    open: bool,
    running: Vec<Running>,
    rows: Vec<AppRow>,
    choices: Vec<Choice>,
    memory: Memory,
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

            if let Some(fix) = fix {
                fixes.push(fix);
            } else if !stream.unsettled {
                found |= self
                    .memory
                    .learn(&stream.app, &stream.volume, stream.muted, fresh);
            }
        }

        let now: Vec<u32> = audio.streams.iter().map(|stream| stream.index).collect();
        // perf-ok: a desktop plays some streams at once; a scan beats building an index
        let ended = self.seen.iter().any(|index| !now.contains(index));
        self.seen = now;

        // Writes nothing unless a level changed.
        if found || ended {
            self.memory.save();
        }

        if self.open {
            self.rebuild(audio, processes);
            for fix in &fixes {
                if let Some(row) = self.row_of_stream(fix.index) {
                    row.volume.clone_from(&fix.volume);
                    row.muted = fix.muted;
                    row.stale = STALE_LISTS;
                }
            }
        }

        fixes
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

        let volume: Vec<u32> = spread(&choice.volume).take(stream.volume.len()).collect();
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
            row.volume = scaled(&row.volume, level);
        }
        row.muted = muted.unwrap_or(row.muted);
        row.stale = STALE_LISTS;

        Some(Change::Silent(Silent {
            app: row.app.clone(),
            volume: row.volume.clone(),
            muted: row.muted,
        }))
    }

    /// Two apps under one name share the server's entry, so writing it would change both.
    pub(crate) fn shares_entry(&self, app: &Identity) -> bool {
        self.memory.shared(app)
    }

    /// Remembers a choice for the first stream; `kept` is what the server did with it.
    pub(crate) fn choose(&mut self, id: u32, kept: Kept) {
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
