use wm_compose::mirror_paint as buffer;
use wm_kms_scanout::blobs;
mod crtc_color;
mod cursor;
pub(crate) mod devices;
mod diagnostics;
mod dispatch;
mod draw;
pub(crate) mod fake_clock;
mod flip;
pub(crate) mod frame_trace;
mod handoff;
pub(crate) mod hdr_auto;
mod hdr_metadata;
pub(crate) mod hdr_switch;
mod head;
mod hotplug;
use wm_input::key_state;
mod monitors;
mod pacing;
mod pause;
mod power;
mod prepared;
use wm_scanout_model::color_restore as restore;
pub(crate) mod resume;
pub(crate) use wm_kms::plan;
use wm_kms_api::phase;
mod routed;
pub(crate) mod scanout;
mod seat;
mod start;
pub(crate) mod startup;
mod target;
mod timing;
mod vblank;
use crate::state::State;
use buffer::Buffer;
use head::Head;
use phase::Phase;
use plan::Result;
pub use plan::{Options, Plan};
use routed::Routed;
use seat::Seat;
pub(crate) use start::{Start, dry_run};
use std::cell::RefCell;
use std::os::fd::AsFd;
use stilra_sys::event::{Poll, StallWatchdog, Timer};
#[cfg(feature = "unit-tests")]
pub(crate) use timing::tests::cursor_state;
#[cfg(feature = "unit-tests")]
pub(crate) use timing::tests::present;
use wm_scanout_model::damage_clips;

pub(crate) use target::Pixels;
pub(crate) use wm_scanout_model::dumb_gauge::{DUMB_BYTES, DUMB_PAINTED_BYTES};

// Keep evdev slots below KMS control tokens and above fixed event-loop tokens.
const INPUT_TOKEN_BASE: u64 = 1 << 54;

/// Whether `token` belongs to a KMS evdev input device slot (excluding `1 << 55`
/// KMS control, hotplug, connector, resume, and secondary-head repaint tokens).
pub(crate) fn is_evdev_token(token: u64) -> bool {
    (INPUT_TOKEN_BASE..hotplug::TOKEN).contains(&token)
}

/// The display: the monitors and the input devices of the console this session has.
pub struct Session<'a> {
    head: Head<'a>,
    /// The monitors beside it, in the order they were added.
    others: Vec<Head<'a>>,
    monitors: monitors::Monitors<'a>,
    seat: Seat<'a>,
    poll: &'a Poll,
    wait: resume::Wait,
    /// Wakes the loop for `wait`. The repaint timer belongs to frames, which move it.
    retry: Timer,
    connectors: wm_kms::connectors::Connectors,
}

impl<'a> Session<'a> {
    pub fn new(
        plan: Plan,
        devices: &'a RefCell<devices::Devices>,
        poll: &'a Poll,
        watchdog: &'a StallWatchdog,
    ) -> Result<Self> {
        let seat = Seat::new(devices, poll)?;
        let output = devices.borrow_mut().numbers(&[&plan])[0];
        let head = Head::new((plan, output), poll, watchdog)?;
        // Made in advance: it is needed when descriptors run out.
        let retry = Timer::registered(poll, resume::TOKEN)?;
        poll.watch(head.plan.card.as_fd(), 6)?;

        Ok(Self {
            head,
            others: Vec::new(),
            monitors: monitors::Monitors::new(poll)?,
            seat,
            poll,
            wait: resume::Wait::default(),
            retry,
            connectors: wm_kms::connectors::Connectors::watch(poll),
        })
    }

    pub(crate) fn inherit_link(&mut self) -> bool {
        self.head.inherit_link()
    }

    pub(crate) fn profile_wait(&self, state: &State) -> Option<stilra_trace::profile::Span> {
        self.head.profile_wait(state)
    }

    /// Fills the KMS part of an HDR report from the device, read-only.
    pub(crate) fn report_facts(&self, facts: &mut wm_kms_api::report::Facts) {
        self.head.report_facts(facts);
    }

    pub fn presented(&self) -> bool {
        self.head.first_presented
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FlipMode {
    Vsync,
    Async,
    AsyncRejected,
}
