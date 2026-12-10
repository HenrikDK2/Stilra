//! `hdr = auto`: drives each auto output through the HDR switch path as HDR
//! content appears and, after the hold time, disappears.

use super::{
    Session,
    devices::Devices,
    hdr_switch::{self, Parts},
    plan::{
        Options,
        hdr::{Auto, Engaged},
    },
};

use crate::{render::hdr_surface::content_on, state::State};
use std::{
    cell::{Cell, RefCell},
    io,
    sync::OnceLock,
    time::{Duration, Instant},
};

use stilra_sys::event::{Poll, StallWatchdog, Timer};
use wm_core::config::HdrMode;

pub(crate) const TOKEN: u64 = (1 << 57) + 18;

/// What `Parts::new` takes, by reference: the KMS devices, session, poll and watchdog.
pub(crate) type Kms<'a, 'k> = (
    &'k Option<RefCell<Devices>>,
    &'a mut Option<Session<'k>>,
    &'k Poll,
    &'k Option<StallWatchdog>,
);

/// Wakes the loop when the hold of an output ends.
pub(crate) struct Wake {
    timer: Timer,
    armed: Cell<Option<Instant>>,
}

impl Wake {
    pub(crate) fn new(poll: &Poll) -> io::Result<Self> {
        Ok(Self {
            timer: Timer::registered(poll, TOKEN)?,
            armed: Cell::new(None),
        })
    }

    pub(crate) fn fired(&mut self) -> io::Result<()> {
        self.armed.set(None);
        self.timer.consume()
    }

    /// Runs the machines at `now` and arms the timer for the next hold end.
    pub(crate) fn step<'k>(
        &self,
        (devices, session, poll, watchdog): Kms<'_, 'k>,
        (options, state): (&mut Options, &mut State),
    ) {
        let now = now();
        let kms = Parts::new(devices.as_ref(), session, poll, watchdog.as_ref());
        let next = step(kms, options, state, now);

        if next == self.armed.get() {
            return;
        }

        let delay = next.map_or(0, |at| {
            at.saturating_duration_since(now).as_nanos().max(1) as u64
        });

        match self.timer.set(delay) {
            Ok(()) => self.armed.set(next),
            Err(error) => stilra_log::warn!("kms", "hdr auto timer: {error}"),
        }
    }
}

/// The monotonic clock the event loop's timers follow, as an `Instant`: under a
/// journey's virtual clock (`stilra-sys/virtual-time`) holds end in virtual time,
/// otherwise this is `Instant::now()`.
pub(crate) fn now() -> Instant {
    static ANCHOR: OnceLock<(Instant, u64)> = OnceLock::new();
    let (instant, nanos) =
        *ANCHOR.get_or_init(|| (Instant::now(), stilra_sys::time::monotonic_ns()));

    instant + Duration::from_nanos(stilra_sys::time::monotonic_ns().saturating_sub(nanos))
}

fn entry<'a>(held: &'a mut Vec<(String, Auto)>, name: &str) -> &'a mut Auto {
    let index = held
        .iter()
        .position(|(held, _)| held == name)
        .unwrap_or_else(|| {
            held.push((name.to_owned(), Auto::default()));
            held.len() - 1
        });

    &mut held[index].1
}

/// One evaluation; the instant the next one is due without other news.
pub(crate) fn step(
    kms: Option<Parts<'_, '_>>,
    options: &mut Options,
    state: &mut State,
    now: Instant,
) -> Option<Instant> {
    if options.backend == "kms" {
        return kms.and_then(|parts| connector(parts, options, state, now));
    }

    outputs(state, now)
}

/// The one connector KMS drives, which shows output 1.
fn connector(
    mut parts: Parts<'_, '_>,
    options: &mut Options,
    state: &mut State,
    now: Instant,
) -> Option<Instant> {
    let held = &parts.session.as_ref()?.plan.name;
    let canvas = state.outputs.first()?.canvas;

    if options.hdr_mode(held) != Some(HdrMode::Auto) {
        state.hdr_auto.clear();
        options.hdr_engaged = Engaged(false);
        return None;
    }

    let name = held.clone();

    let content = content_on(state, canvas);
    state.hdr_auto.retain(|(held, _)| *held == name);
    let auto = entry(&mut state.hdr_auto, &name);
    auto.sync(options.hdr_engaged.0);

    if let Some(on) = auto.step(now, content) {
        let mut moved = *auto;

        if let Err(reason) = hdr_switch::engage(&mut parts, options, state, on) {
            moved.refused(now, on);
            stilra_log::warn!("kms", "hdr auto kept the signalling: {reason}");
        }

        *entry(&mut state.hdr_auto, &name) = moved;
    }

    entry(&mut state.hdr_auto, &name).deadline()
}

/// Outputs of the backends that switch HDR per output (nested, headless).
fn outputs(state: &mut State, now: Instant) -> Option<Instant> {
    state.per_output_hdr?;

    if !state
        .outputs
        .iter()
        .any(|output| state.hdr_mode(&output.name) == Some(HdrMode::Auto))
    {
        state.hdr_auto.clear();
        return None;
    }

    let mut due = None::<Instant>;
    let mut changed = false;
    let wanted = state
        .outputs
        .iter()
        .map(|output| (output.name.clone(), output.canvas))
        .collect::<Vec<_>>();

    let autos = wanted
        .iter()
        .filter(|(name, _)| state.hdr_mode(name) == Some(HdrMode::Auto))
        .map(|(name, _)| name.clone())
        .collect::<Vec<_>>();
    state.hdr_auto.retain(|(held, _)| autos.contains(held));

    for (name, canvas) in wanted {
        if state.hdr_mode(&name) != Some(HdrMode::Auto) {
            continue;
        }

        let content = content_on(state, canvas);
        let auto = entry(&mut state.hdr_auto, &name);
        changed |= auto.step(now, content).is_some();
        due = due.into_iter().chain(auto.deadline()).min();
    }

    if changed && let Some(settings) = state.color_control.base().cloned() {
        state.reapply_hdr(&settings);
    }

    due
}
