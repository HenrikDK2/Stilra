//! Seam between ScreenCast Start and the picker UI (slice S11).
//!
//! `Host` is the real picker (overlay surfaces on wm's private connection).
//! Without a wm connection, `Unavailable` fails every pick (Start response 2).
//! `WM_TEST_PORTAL_PICK` scripts the answer for flows: `cancel`, `hold` (never
//! answers, like a user who has not chosen yet), or
//! `<persist choice 0-2> <source>[ <options>]`, for example `2 output:HEADLESS-1`.
//! A color pick (PickColor) answers `color <x> <y>` with that frame pixel after
//! the frame arrives; `cancel` and `hold` act as for sharing.
use crate::source::{Options, Selection, Source};
use stilra_share_protocol::client::{
    wm_share_consent_v1::{self, WmShareConsentV1},
    wm_share_v1::WmShareV1,
};

use stilra_wlclient::wayland_client::Connection;

use std::os::fd::BorrowedFd;
use stilra_color::Rgba;
use stilra_image::Image;

mod access;
mod bind;
mod bind_keys;
mod bind_ui;
mod color_ui;
mod consent;
mod data;
mod feed;
pub mod glob;
mod hit;
mod host;
mod host_bind;
mod host_color;
mod host_configure;
mod host_cursor;
mod host_events;
mod host_field;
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
mod preselect;
mod region_ui;
mod session;
mod settings;
pub mod slot;
pub mod source;
mod surface;
mod thumbs;
pub mod trigger;
mod ui;

pub use access::{AccessOutcome, AccessRequest};
pub use bind::{BindItem, BindOutcome, BindRequest};

/// Why a pick opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickKind {
    ScreenCast,
    /// Screenshot call: choose a source for one still image.
    Screenshot,
    /// PickColor: a loupe over one output, a click picks a pixel.
    Color,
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
    pub preselect: Option<Source>,
    /// Remember control shown (non-empty app id, persist requested, config allows).
    pub remember: bool,
}

pub enum PickOutcome {
    /// `persist` is the Remember choice: 0 this time, 1 while running, 2 until revoked.
    Chosen {
        selection: Selection,
        persist: u32,
    },
    /// A color pick: the clicked pixel.
    Color(Rgba),
    Cancelled,
    Failed,
}

pub trait Picker {
    /// Opens a frontend permission prompt if this picker can present it.
    fn open_access(&mut self, _request: AccessRequest) -> bool {
        false
    }

    fn close_access(&mut self, _handle: &str) {}

    fn take_access(&mut self) -> Vec<(String, AccessOutcome)> {
        Vec::new()
    }

    fn open(&mut self, request: PickRequest);

    /// Abandons an open pick; no outcome follows.
    fn close(&mut self, ticket: u64);

    /// Moves finished picks into `outcomes`. Called after every event batch.
    fn take_outcomes(&mut self, outcomes: &mut Vec<(u64, PickOutcome)>);

    /// Moves color picks whose overlay is up into `views`: the ticket and the
    /// output it covers. The caller answers each with [`show_frame`](Self::show_frame).
    fn take_views(&mut self, _views: &mut Vec<(u64, String)>) {}

    /// The capture of the output behind the color pick `ticket`; the loupe
    /// reads its pixels.
    fn show_frame(&mut self, _ticket: u64, _frame: Image) {}

    /// Initial appearance and subsequent validated config updates.
    fn set_look(&mut self, _look: &stilra_config::Look) {}

    /// The wm connection exists; real pickers draw on it.
    fn attach(&mut self, _connection: &Connection, _share: Option<&WmShareV1>) {}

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

    /// wm withdrew the consent request behind `object`.
    fn consent_cancelled(&mut self, _object: &WmShareConsentV1) {}

    /// Shows the GlobalShortcuts approval dialog; the answer comes through
    /// [`take_binds`](Self::take_binds).
    fn bind(&mut self, request: BindRequest);

    /// Abandons an open approval dialog; no answer follows.
    fn close_bind(&mut self, ticket: u64);

    /// Moves answered approval dialogs into `answers`.
    fn take_binds(&mut self, answers: &mut Vec<(u64, BindOutcome)>);
}

pub fn from_environment() -> Box<dyn Picker> {
    match stilra_sys::fixture_var!("WM_TEST_PORTAL_PICK").and_then(|value| value.into_string().ok())
    {
        Some(script) => Box::new(Scripted {
            script,
            finished: Vec::new(),
            views: Vec::new(),
            picked: Vec::new(),
            bind: bind::BindScript::default(),
        }),
        None => Box::new(host_wm::Real(host::Host::new())),
    }
}

/// Test hook: answers every pick at once with the scripted choice.
struct Scripted {
    script: String,
    /// Open picks: session ticket and requested source types.
    finished: Vec<(u64, u32)>,
    /// Color picks whose overlay the portal has not seen yet.
    views: Vec<u64>,
    /// Color picks clicked after their frame arrived.
    picked: Vec<(u64, PickOutcome)>,
    bind: bind::BindScript,
}

/// Output the scripted color overlay covers.
const SCRIPT_OUTPUT: &str = "HEADLESS-1";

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
        let shows_overlay = self.script == "hold" || self.script.starts_with("color ");

        if request.kind == PickKind::Color && shows_overlay {
            self.views.push(request.ticket);
        } else {
            self.finished.push((request.ticket, request.types));
        }
    }

    fn take_views(&mut self, views: &mut Vec<(u64, String)>) {
        let output = SCRIPT_OUTPUT.to_owned();

        views.extend(
            std::mem::take(&mut self.views)
                .into_iter()
                .map(|ticket| (ticket, output.clone())),
        );
    }

    /// `color <x> <y>`: clicks that pixel of the frame.
    fn show_frame(&mut self, ticket: u64, frame: Image) {
        let mut words = self.script.split(' ').skip(1);
        let x = words.next().and_then(|word| word.parse::<usize>().ok());
        let y = words.next().and_then(|word| word.parse::<usize>().ok());

        let pixel = x
            .zip(y)
            .filter(|&(x, y)| x < frame.width && y < frame.height)
            .map(|(x, y)| frame.pixels[y * frame.width + x]);

        let outcome = match pixel {
            Some(argb) => PickOutcome::Color(Rgba::opaque(
                (argb >> 16) as u8,
                (argb >> 8) as u8,
                argb as u8,
            )),
            None => PickOutcome::Failed,
        };

        self.picked.push((ticket, outcome));
    }

    fn close(&mut self, ticket: u64) {
        self.finished.retain(|&(open, _)| open != ticket);
        self.views.retain(|&open| open != ticket);
    }

    fn bind(&mut self, request: BindRequest) {
        self.bind.open(&request);
    }

    fn close_bind(&mut self, ticket: u64) {
        self.bind.close(ticket);
    }

    fn take_binds(&mut self, answers: &mut Vec<(u64, BindOutcome)>) {
        self.bind.take(answers);
    }

    fn take_outcomes(&mut self, outcomes: &mut Vec<(u64, PickOutcome)>) {
        if self.script == "hold" {
            return;
        }

        outcomes.append(&mut self.picked);

        for (ticket, types) in std::mem::take(&mut self.finished) {
            outcomes.push((ticket, self.outcome(types)));
        }
    }
}
