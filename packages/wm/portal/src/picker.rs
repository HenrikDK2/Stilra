//! Seam between ScreenCast Start and the picker UI (slice S11).
//!
//! `Host` is the real picker (overlay surfaces on wm's private connection).
//! Without a wm connection, `Unavailable` fails every pick (Start response 2).
//! `WM_TEST_PORTAL_PICK` scripts the answer for flows: `cancel`, `hold` (never
//! answers, like a user who has not chosen yet), or
//! `<persist choice 0-2> <source>[ <options>]`, for example `2 output:HEADLESS-1`.
use crate::{
    grants::source::{Options, SOURCE_MONITOR, SOURCE_WINDOW, Selection, Source},
    protocol::share::wm_share_consent_v1::{self, WmShareConsentV1},
    wm::WmLink,
};

use std::os::fd::BorrowedFd;

mod consent;
mod data;
mod feed;
mod hit;
mod host;
mod host_events;
mod host_outcome;
mod host_paint;
mod host_region;
mod host_timers;
mod host_wm;
mod images;
mod input;
mod keys;
mod layout;
mod model;
mod paint;
mod paint_side;
mod paint_tabs;
mod pointer;
mod region_ui;
mod session;
mod surface;
mod thumbs;
mod ui;

pub use host::DIRECT_TICKET;

/// Why a pick opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickKind {
    ScreenCast,
    /// wm asked: choose a new source for a running session.
    Switch,
    /// wm asked: choose a source for one still image.
    Screenshot,
}

/// A direct capture client asking for consent (`wm_share_v1.consent_request`).
pub struct ConsentRequest {
    pub object: WmShareConsentV1,
    pub exe: String,
    pub app_id: String,
    /// `wm_share_v1.source_kind` value.
    pub source_kind: u32,
    pub label: String,
}

pub struct PickRequest {
    /// Session ticket; one open pick per session.
    pub ticket: u64,
    pub kind: PickKind,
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

    /// The wm connection exists; real pickers draw on it.
    fn attach(&mut self, _link: &WmLink) {}

    /// Timer descriptor the portal loop must watch, if any.
    fn timer(&self) -> Option<BorrowedFd<'_>> {
        None
    }

    /// The wm connection or the timer woke the loop.
    fn dispatch(&mut self) {}

    /// wm asked for a consent dialog; no UI means deny.
    fn consent(&mut self, request: ConsentRequest) {
        request.object.answer(wm_share_consent_v1::Answer::Deny);
    }

    /// wm opened a switch or screenshot picker.
    fn direct(&mut self, _kind: PickKind) {}

    /// wm withdrew the consent request behind `object`.
    fn consent_cancelled(&mut self, _object: &WmShareConsentV1) {}
}

pub fn from_environment() -> Box<dyn Picker> {
    match std::env::var("WM_TEST_PORTAL_PICK") {
        Ok(script) => Box::new(Scripted {
            script,
            finished: Vec::new(),
        }),
        Err(_) => Box::new(host_wm::Real(host::Host::new())),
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

    fn direct(&mut self, _kind: PickKind) {
        self.finished
            .push((DIRECT_TICKET, SOURCE_MONITOR | SOURCE_WINDOW));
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
