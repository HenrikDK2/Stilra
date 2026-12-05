//! `org.freedesktop.impl.portal.Screenshot` v3 and the Print key.
//!
//! An interactive Screenshot call opens the picker in screenshot mode; Print
//! opens it from wm (`DIRECT_TICKET`). Either way the chosen source is
//! captured as one still through wm, encoded as PNG on a worker thread and
//! saved under `<pictures>/Screenshots`. A call answers with the file's
//! `file://` URI; Print only saves. Non-interactive calls skip the picker and
//! capture the first output. PickColor shares the capture path (see `color`).
mod color;
mod job;
mod request;
mod save;
mod saver;
mod stage;

use crate::{
    bus::Bus,
    capture::{Key, WmRequest, reason},
    grants::source::Selection,
    picker::{DIRECT_TICKET, PickOutcome, Picker},
    screencast::{RESPONSE_CANCELLED, RESPONSE_OTHER, RESPONSE_SUCCESS, response},
};

use job::{Job, Origin, Stage};
use saver::Saver;
use std::{io, os::fd::BorrowedFd};
use stilra_color::Rgba;
use stilra_dbus::{Interface, Value};

pub const INTERFACE: &str = "org.freedesktop.impl.portal.Screenshot";

/// Screen, window and area, matching the picker tabs.
const TARGETS: u32 = 7;
const VERSION: u32 = 3;

/// Capture keys and picker tickets of stills start here, above any
/// ScreenCast ticket.
const KEY_BASE: u64 = 1 << 62;

pub fn interface() -> Interface {
    let mut interface = Interface::default();

    interface.property("AvailableTargets", Value::U32(TARGETS), false);
    interface.property("version", Value::U32(VERSION), false);

    interface
}

/// What a screenshot step may touch besides its own jobs.
pub struct Env<'a> {
    pub bus: &'a mut Bus,
    pub picker: &'a mut dyn Picker,
    /// Requests for wm, applied after the current event batch.
    pub requests: &'a mut Vec<WmRequest>,
    /// The private connection to wm exists.
    pub wm: bool,
}

/// How a job ended.
enum Outcome {
    /// `file://` URI of the saved PNG.
    Saved(String),
    /// PickColor: the clicked pixel.
    Color(Rgba),
    Cancelled,
    Failed,
}

/// Screenshot jobs in flight.
pub struct Screenshots {
    jobs: Vec<Job>,
    next_key: u64,
    saver: Saver,
}

impl Screenshots {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            jobs: Vec::new(),
            next_key: KEY_BASE,
            saver: Saver::new()?,
        })
    }

    /// Descriptor to watch; readable when a save finished.
    pub fn saved_fd(&self) -> BorrowedFd<'_> {
        self.saver.fd()
    }

    /// The picker ticket belongs to a screenshot (a call or the Print key).
    pub fn owns_ticket(&self, ticket: u64) -> bool {
        ticket == DIRECT_TICKET || self.owns_key(ticket)
    }

    /// The wm capture key belongs to a screenshot.
    pub fn owns_key(&self, key: Key) -> bool {
        self.jobs.iter().any(|job| job.key == key)
    }

    fn new_job(&mut self, origin: Origin, app_id: String, stage: Stage) -> Key {
        self.next_key += 1;

        let key = self.next_key;

        self.jobs.push(Job::new(key, origin, app_id, stage));

        key
    }

    /// A picker answer for a Screenshot call or the Print key.
    pub fn pick_outcome(
        &mut self,
        ticket: u64,
        outcome: PickOutcome,
        env: &mut Env,
    ) -> io::Result<()> {
        let key = match (ticket, &outcome) {
            // Print only exists once something was chosen.
            (DIRECT_TICKET, PickOutcome::Chosen { .. }) => {
                self.new_job(Origin::Print, String::new(), Stage::Picking)
            }
            (DIRECT_TICKET, _) => return Ok(()),
            _ => ticket,
        };

        match outcome {
            PickOutcome::Chosen { selection, .. } => self.locate(key, Some(selection), env),
            PickOutcome::Color(color) => self.finish(key, Outcome::Color(color), env),
            PickOutcome::Cancelled => self.finish(key, Outcome::Cancelled, env),
            PickOutcome::Failed => self.finish(key, Outcome::Failed, env),
        }
    }

    /// Asks wm for its topology to resolve `selection` (`None`: first output).
    fn locate(&mut self, key: Key, selection: Option<Selection>, env: &mut Env) -> io::Result<()> {
        let Some(job) = self.jobs.iter_mut().find(|job| job.key == key) else {
            return Ok(());
        };

        job.stage = Stage::Locating(selection);
        env.requests.push(WmRequest::QueryTopology { key });

        Ok(())
    }

    /// Ends the job with `key`: answers its call and stops its wm session.
    fn finish(&mut self, key: Key, outcome: Outcome, env: &mut Env) -> io::Result<()> {
        let Some(index) = self.jobs.iter().position(|job| job.key == key) else {
            return Ok(());
        };

        let job = self.jobs.remove(index);

        // A color pick's session ended with its frame.
        if !matches!(job.stage, Stage::Choosing) {
            env.requests.push(WmRequest::Stop {
                key,
                reason: reason::CLIENT,
            });
        }

        let call = match job.origin {
            Origin::Request { call, .. } => call,
            Origin::Color { call, .. } => {
                // No-op when the picker itself ended the pick.
                env.picker.close(key);

                call
            }
            Origin::Print => {
                report_print(&outcome);
                return Ok(());
            }
        };

        let (code, results) = match outcome {
            Outcome::Saved(uri) => (
                RESPONSE_SUCCESS,
                vec![("uri".to_owned(), Value::String(uri))],
            ),
            Outcome::Color(color) => (RESPONSE_SUCCESS, color::color_results(color)),
            Outcome::Cancelled => (RESPONSE_CANCELLED, vec![]),
            Outcome::Failed => (RESPONSE_OTHER, vec![]),
        };

        env.bus.send(response(&call, code, results))
    }
}

/// Print has no caller: the log is its only report.
fn report_print(outcome: &Outcome) {
    match outcome {
        Outcome::Saved(uri) => stilra_log::info!("app", "wm-portal: screenshot saved {uri}"),
        Outcome::Failed => stilra_log::warn!("app", "wm-portal: screenshot failed"),
        Outcome::Color(_) | Outcome::Cancelled => {}
    }
}
