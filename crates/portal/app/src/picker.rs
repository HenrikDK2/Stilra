//! Seam between ScreenCast Start and the picker UI (slice S11).
//!
//! Until the picker ships, `Unavailable` fails every pick (Start response 2).
//! `WM_TEST_PORTAL_PICK` scripts the answer for flows: `cancel`, `hold` (never
//! answers, like a user who has not chosen yet), or
//! `<persist choice 0-2> <source>[ <options>]`, for example `2 output:HEADLESS-1`.
use crate::grants::source::{Options, Selection, Source};

pub struct PickRequest {
    /// Session ticket; one open pick per session.
    pub ticket: u64,
    pub app_id: String,
    /// ScreenCast source type mask the app asked for.
    pub types: u32,
    /// Remember control shown (non-empty app id, persist requested, config allows).
    pub remember: bool,
}

pub enum PickOutcome {
    /// `persist` is the Remember choice: 0 this time, 1 while running, 2 until revoked.
    Chosen {
        selection: Selection,
        persist: u32,
    },
    Cancelled,
    Failed,
}

pub trait Picker {
    fn open(&mut self, request: PickRequest);

    /// Abandons an open pick; no outcome follows.
    fn close(&mut self, ticket: u64);

    /// Moves finished picks into `outcomes`. Called after every event batch.
    fn take_outcomes(&mut self, outcomes: &mut Vec<(u64, PickOutcome)>);
}

pub fn from_environment() -> Box<dyn Picker> {
    match std::env::var("WM_TEST_PORTAL_PICK") {
        Ok(script) => Box::new(Scripted {
            script,
            finished: Vec::new(),
        }),
        Err(_) => Box::new(Unavailable::default()),
    }
}

/// No picker UI in this build: every pick fails.
#[derive(Default)]
struct Unavailable {
    finished: Vec<u64>,
}

impl Picker for Unavailable {
    fn open(&mut self, request: PickRequest) {
        self.finished.push(request.ticket);
    }

    fn close(&mut self, ticket: u64) {
        self.finished.retain(|&finished| finished != ticket);
    }

    fn take_outcomes(&mut self, outcomes: &mut Vec<(u64, PickOutcome)>) {
        let failed = self.finished.drain(..);

        outcomes.extend(failed.map(|ticket| (ticket, PickOutcome::Failed)));
    }
}

/// Test hook: answers every pick at once with the scripted choice.
struct Scripted {
    script: String,
    /// Open picks: session ticket and requested source types.
    finished: Vec<(u64, u32)>,
}

impl Scripted {
    fn outcome(&self, request_types: u32) -> PickOutcome {
        if self.script == "cancel" {
            return PickOutcome::Cancelled;
        }

        let mut words = self.script.split(' ');
        let persist = words.next().and_then(|word| word.parse().ok());
        let source = words.next().and_then(Source::parse);
        let options = Options::parse(words.next().unwrap_or(""));

        match (persist, source, options) {
            (Some(persist), Some(source), Some(options))
                if source.source_type() & request_types != 0 =>
            {
                PickOutcome::Chosen {
                    selection: Selection { source, options },
                    persist,
                }
            }

            _ => PickOutcome::Failed,
        }
    }
}

impl Picker for Scripted {
    fn open(&mut self, request: PickRequest) {
        self.finished.push((request.ticket, request.types));
    }

    fn close(&mut self, ticket: u64) {
        self.finished.retain(|&(open, _)| open != ticket);
    }

    fn take_outcomes(&mut self, outcomes: &mut Vec<(u64, PickOutcome)>) {
        if self.script == "hold" {
            return;
        }

        for (ticket, types) in std::mem::take(&mut self.finished) {
            outcomes.push((ticket, self.outcome(types)));
        }
    }
}
