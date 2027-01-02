//! `hdr = auto`: drives each auto output through the HDR switch path as HDR
//! content appears and, after the hold time, disappears.

use crate::Display;
use crate::hdr_switch::{self, Parts};
use std::{
    cell::{Cell, RefCell},
    io,
    ops::DerefMut,
    sync::OnceLock,
    time::{Duration, Instant},
};
use stilra_sys::event::{Poll, StallWatchdog, Timer};
use wm_backend_kms::devices::Devices;
use wm_color_ops::hdr_switch::reapply_hdr;
use wm_hdr::visibility::content_on;
use wm_kms_plan::plan::{Options, hdr::Auto};
use wm_links::contracts::OutputGlobalsState as _;
use wm_settings::config::HdrMode;
use wm_state::State;

pub const TOKEN: u64 = (1 << 57) + 18;

/// What `Parts::new` takes, by reference: the KMS devices, session, poll and watchdog.
pub type Kms<'a, 'k, S> = (
    &'k Option<RefCell<Devices>>,
    &'a mut Option<S>,
    &'k Poll,
    &'k Option<StallWatchdog>,
);

/// Wakes the loop when the hold of an output ends.
pub struct Wake {
    timer: Timer,
    armed: Cell<Option<Instant>>,
}

impl Wake {
    pub fn new(poll: &Poll) -> io::Result<Self> {
        Ok(Self {
            timer: Timer::registered(poll, TOKEN)?,
            armed: Cell::new(None),
        })
    }

    pub fn fired(&mut self) -> io::Result<()> {
        if self.timer.expired()? {
            self.armed.set(None);
        }

        Ok(())
    }

    /// Runs the machines at `now` and arms the timer for the next hold end.
    pub fn step<'k, S: DerefMut<Target = Display<'k>>>(
        &self,
        (devices, session, poll, watchdog): Kms<'_, 'k, S>,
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
/// journey's virtual clock (`stilra-sys/test-switches`) holds end in virtual time,
/// otherwise this is `Instant::now()`.
pub fn now() -> Instant {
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
pub fn step<'k, S: DerefMut<Target = Display<'k>>>(
    kms: Option<Parts<'_, 'k, S>>,
    options: &mut Options,
    state: &mut State,
    now: Instant,
) -> Option<Instant> {
    if options.backend == "kms" {
        return kms.and_then(|parts| connectors(parts, options, state, now));
    }

    outputs(state, now)
}

/// The monitors KMS drives.
fn connectors<'k, S: DerefMut<Target = Display<'k>>>(
    mut parts: Parts<'_, 'k, S>,
    options: &mut Options,
    state: &mut State,
    now: Instant,
) -> Option<Instant> {
    let session = parts.session.as_ref()?;
    if session.waits_for_output() {
        return None;
    }
    let lit: Vec<(u32, String)> = session
        .heads()
        .map(|head| (head.output, head.plan.name.clone()))
        .collect();
    let held = |name: &String| lit.iter().any(|(_, lit)| lit == name);
    state.hdr.auto.retain(|(name, _)| held(name));

    lit.iter()
        .filter_map(|(output, name)| connector(&mut parts, (*output, name), options, state, now))
        .min()
}

fn connector<'k, S: DerefMut<Target = Display<'k>>>(
    parts: &mut Parts<'_, 'k, S>,
    (output, name): (u32, &str),
    options: &mut Options,
    state: &mut State,
    now: Instant,
) -> Option<Instant> {
    let canvas = state.output_by_id(output)?.canvas;

    if options.hdr_mode(name) != Some(HdrMode::Auto) {
        state.hdr.auto.retain(|(held, _)| held != name);
        options.hdr_engaged.remove(name);
        return None;
    }

    let content = content_on(state, canvas);
    let auto = entry(&mut state.hdr.auto, name);
    auto.sync(options.hdr_engaged.contains(name));

    let Some(on) = auto.step(now, content) else {
        return auto.deadline();
    };

    // Only the switch can replace the active connector.
    let mut moved = *auto;

    if let Err(reason) = hdr_switch::engage(parts, output, options, state, on) {
        moved.refused(now, on);
        stilra_log::warn!("kms", "hdr auto kept the signalling: {reason}");
    }

    *entry(&mut state.hdr.auto, name) = moved;
    moved.deadline()
}

/// Outputs of the backends that switch HDR per output (headless).
fn outputs(state: &mut State, now: Instant) -> Option<Instant> {
    state.hdr.per_output?;

    if !state
        .outputs
        .iter()
        .any(|output| state.hdr_mode(&output.name) == Some(HdrMode::Auto))
    {
        state.hdr.auto.clear();
        return None;
    }

    let mut due = None::<Instant>;
    let mut changed = false;
    // Keep hold deadlines by name across output reordering and discard stale modes.
    let mut autos = std::mem::take(&mut state.hdr.auto);
    autos.retain(|(name, _)| {
        state.outputs.iter().any(|output| output.name == *name)
            && state.hdr_mode(name) == Some(HdrMode::Auto)
    });

    for output in &state.outputs {
        if state.hdr_mode(&output.name) != Some(HdrMode::Auto) {
            continue;
        }

        let content = content_on(state, output.canvas);
        let auto = entry(&mut autos, &output.name);
        changed |= auto.step(now, content).is_some();
        due = due.into_iter().chain(auto.deadline()).min();
    }
    state.hdr.auto = autos;

    if changed && let Some(settings) = state.render.color_control.base().cloned() {
        reapply_hdr(state, &settings);
    }

    due
}

#[cfg(test)]
mod tests;
