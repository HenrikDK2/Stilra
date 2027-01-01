//! `hdr = auto`: drives each auto output through the HDR switch path as HDR
//! content appears and, after the hold time, disappears.

use super::Session;
use super::devices::Devices;
use super::hdr_switch::Parts;
use super::hdr_switch::{self};
use super::plan::Options;
use super::plan::hdr::Auto;
use crate::output::output_scale::hdr_mode;
#[cfg(feature = "unit-tests")]
use crate::output::output_scale::mixed_hdr;
use crate::output::output_scale::reapply_hdr;
#[cfg(feature = "unit-tests")]
use crate::output::outputs::add_outputs;

use crate::render::hdr_surface::content_on;
use crate::state::State;
use std::cell::Cell;
use std::cell::RefCell;
use std::io;
use std::sync::OnceLock;
use std::time::Duration;
use std::time::Instant;

use stilra_sys::event::Poll;
use stilra_sys::event::StallWatchdog;
use stilra_sys::event::Timer;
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
        if self.timer.expired()? {
            self.armed.set(None);
        }

        Ok(())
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
/// journey's virtual clock (`stilra-sys/test-switches`) holds end in virtual time,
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
        return kms.and_then(|parts| connectors(parts, options, state, now));
    }

    outputs(state, now)
}

/// The monitors KMS drives.
fn connectors(
    mut parts: Parts<'_, '_>,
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

fn connector(
    parts: &mut Parts<'_, '_>,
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
        .any(|output| hdr_mode(state, &output.name) == Some(HdrMode::Auto))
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
            && hdr_mode(state, name) == Some(HdrMode::Auto)
    });

    for output in &state.outputs {
        if hdr_mode(state, &output.name) != Some(HdrMode::Auto) {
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

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn holds_follow_auto_outputs_across_reorder_override_and_removal() {
    let (_display, mut state, _client) = super::cursor_state();
    add_outputs(&mut state, 1);
    state.hdr.per_output = Some(false);
    state.hdr.global = Some(HdrMode::Auto);
    let first = state.outputs[0].name.clone();
    let second = state.outputs[1].name.clone();
    let now = Instant::now();

    assert_eq!(outputs(&mut state, now), None);
    assert_eq!(state.hdr.auto.len(), 2);
    entry(&mut state.hdr.auto, &first).sync(true);
    let deadline = outputs(&mut state, now).expect("hold after content disappears");
    let now = now + Duration::from_millis(1);
    state.outputs.swap(0, 1);
    assert_eq!(outputs(&mut state, now), Some(deadline));
    state.hdr.overrides.push((second, HdrMode::Off));
    assert_eq!(outputs(&mut state, now), Some(deadline));
    assert_eq!(state.hdr.auto.len(), 1);
    assert_eq!(state.hdr.auto[0].0, first);

    state.outputs.pop();
    assert_eq!(outputs(&mut state, now), None);
    assert!(state.hdr.auto.is_empty());
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn an_expired_hdr_hold_restores_sdr_tuning_while_another_head_stays_hdr() {
    let (_display, mut state, _client) = super::cursor_state();
    add_outputs(&mut state, 1);
    state.hdr.per_output = Some(true);
    let left = state.outputs[0].name.clone();
    state.hdr.overrides.push((left.clone(), HdrMode::Auto));
    entry(&mut state.hdr.auto, &left).sync(true);
    let config = wm_core::config::Config::parse(
        "output {\n brightness = 60\n night-temperature = 3400\n}\n",
        wm_core::keymap::Mods::SUPER,
    )
    .unwrap();
    let settings = crate::render::output_color::Settings::reloaded(&config, None, None);
    reapply_hdr(&mut state, &settings);
    assert!(state.render.sdr_output.is_none());

    let deadline = outputs(&mut state, Instant::now()).expect("content hold");
    outputs(&mut state, deadline);
    assert!(mixed_hdr(&state));
    assert!(!state.outputs[0].hdr && state.outputs[1].hdr);
    let shown = state.render.sdr_output.as_ref().unwrap();
    assert_eq!(shown.config().0.brightness, 60);
    let expected = wm_kms::sdr::transform(&config.color, Some(3400.), &None);
    let mut warm = [0];
    expected.rows().argb8888(&[0xffab_cdef], &mut warm, false);
    let mut actual = [0];
    shown
        .transform
        .rows()
        .argb8888(&[0xffab_cdef], &mut actual, false);
    assert_eq!(actual, warm);
}
