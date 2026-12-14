//! Runtime HDR on/off: one modeset through the pause and resume path.

use super::{
    Session,
    devices::Devices,
    plan::{
        Options, Plan,
        hdr::{Engaged, Request},
    },
};

use wm_core::config::HdrMode;

use super::Start as _;
use crate::state::State;
use std::{cell::RefCell, os::fd::AsFd};
use stilra_sys::event::{Poll, StallWatchdog};
use stilra_sys_display::drm;

#[cfg(test)]
#[path = "hdr_switch_tests.rs"]
mod tests;

pub(crate) struct Parts<'a, 'k> {
    pub devices: &'k RefCell<Devices>,
    pub session: &'a mut Option<Session<'k>>,
    pub poll: &'k Poll,
    pub watchdog: &'k StallWatchdog,
}

impl<'a, 'k> Parts<'a, 'k> {
    /// `None` without KMS (`devices` unset).
    pub(crate) fn new(
        devices: Option<&'k RefCell<Devices>>,
        session: &'a mut Option<Session<'k>>,
        poll: &'k Poll,
        watchdog: Option<&'k StallWatchdog>,
    ) -> Option<Self> {
        Some(Self {
            devices: devices?,
            session,
            poll,
            watchdog: watchdog?,
        })
    }
}

/// Plans the active connector as if `on` were requested (`None`: as the options
/// resolve it); nothing is committed. The connector was already changed by the
/// active plan, so the restore values come from it, not from this discover.
fn candidate(
    devices: &RefCell<Devices>,
    active: &Session<'_>,
    options: &mut Options,
    request: Option<Request>,
) -> Result<Plan, String> {
    let fd = active
        .plan
        .card
        .as_fd()
        .try_clone_to_owned()
        .map_err(|error| error.to_string())?;
    let plan = match request {
        Some(request) => {
            options.with_request(request, |options| devices.borrow().resume(options, fd))
        }
        None => devices.borrow().resume(options, fd),
    };

    let mut plan = plan.map_err(|error| error.to_string())?;
    plan.inherit_restore(&active.plan);

    Ok(plan)
}

fn check(plan: &Plan, on: bool) -> Result<(), String> {
    if plan.color.hdr.is_some() == on {
        return Ok(());
    }

    Err(plan
        .color
        .fallback_reason()
        .unwrap_or("display reports no HDR support")
        .to_owned())
}

/// `Ok` when the active connector can enter HDR; else why not.
pub(crate) fn probe(
    devices: &RefCell<Devices>,
    session: Option<&Session<'_>>,
    options: &mut Options,
) -> Result<(), String> {
    let active = session.ok_or("display not active")?;
    check(
        &candidate(devices, active, options, Some(Request::On))?,
        true,
    )
}

impl Session<'_> {
    /// Asks the driver whether the modeset this session starts with is acceptable.
    fn test_modeset(&self) -> Result<(), String> {
        self.initial
            .commit(drm::TEST_ONLY | drm::ALLOW_MODESET, 0)
            .map_err(|error| format!("TEST_ONLY check rejected the modeset ({error})"))
    }
}

/// Whether the active session drives HDR.
pub(crate) fn active(session: Option<&Session<'_>>) -> bool {
    session.is_some_and(|session| session.plan.color.hdr.is_some())
}

/// DRM connector name (`DP-1`) of the active session.
pub(crate) fn connector(session: Option<&Session<'_>>) -> Option<String> {
    session.map(|session| session.plan.name.clone())
}

fn start(
    parts: &mut Parts<'_, '_>,
    options: &mut Options,
    state: &mut State,
    plan: Plan,
) -> Result<(), String> {
    options
        .start_planes(state, None, Some(&plan))
        .map_err(|error| error.to_string())?;

    if state.render.output_color.take().is_some() {
        state.set_output_color(Default::default());
    }

    options.start_color(state, Some(&plan), "kms");
    let mut session = Session::new(plan, parts.devices, parts.poll, parts.watchdog)
        .map_err(|error| error.to_string())?;

    if session.plan.color.hdr.is_some()
        && let Err(reason) = session.test_modeset()
    {
        let _ = session.pause(state, false);

        return Err(reason);
    }

    session
        .open_inputs(state)
        .map_err(|error| error.to_string())?;
    *parts.session = Some(session);
    state.dirty.add(state.bounds());
    Ok(())
}

/// Runs the active output as `request` says, then `set` records it in the options.
/// The modeset happens only when the signalling changes; any refusal happens
/// before it and leaves the display and the options untouched.
fn apply(
    parts: &mut Parts<'_, '_>,
    options: &mut Options,
    state: &mut State,
    request: Request,
    set: impl Fn(&mut Options),
) -> Result<(), String> {
    let active = parts.session.as_ref().ok_or("display not active")?;
    let plan = candidate(parts.devices, active, options, Some(request))?;

    if request == Request::On {
        check(&plan, true)?;
    }

    same_size(&plan, state)?;

    if plan.color.same_signalling(&active.plan.color) {
        set(options);
        return Ok(());
    }

    let rollback = Request::from(active.plan.color.hdr.is_some());
    let rollback = candidate(parts.devices, active, options, Some(rollback))?;
    let held = (options.runtime_hdr, options.hdr_engaged);
    set(options);

    swap(parts, options, state, plan, rollback)
        .inspect_err(|_| (options.runtime_hdr, options.hdr_engaged) = held)
}

/// `stilra hdr on|auto|off`: the runtime mode of the active output. `content` is
/// whether HDR content is visible now; `auto` starts from it.
pub(crate) fn set_mode(
    parts: &mut Parts<'_, '_>,
    options: &mut Options,
    state: &mut State,
    mode: HdrMode,
    content: bool,
) -> Result<(), String> {
    let engaged = mode == HdrMode::Auto && content;

    let request = match mode {
        HdrMode::On => Request::On,
        HdrMode::Off => Request::Off,
        HdrMode::Auto => Request::Content { engaged },
    };

    apply(parts, options, state, request, |options| {
        options.runtime_hdr = Some(mode);
        options.hdr_engaged = Engaged(engaged);
    })
}

/// `hdr = auto`: the active output enters (`on`) or leaves HDR signalling for content.
pub(crate) fn engage(
    parts: &mut Parts<'_, '_>,
    options: &mut Options,
    state: &mut State,
    on: bool,
) -> Result<(), String> {
    apply(
        parts,
        options,
        state,
        Request::Content { engaged: on },
        |options| options.hdr_engaged = Engaged(on),
    )
}

/// Config reload: re-plans the active connector with the reloaded `hdr`, peak, min
/// and `hdr-metadata`, and modesets only when its signalling changes. A refusal
/// keeps the previous signalling.
pub(crate) fn reload(
    parts: &mut Parts<'_, '_>,
    options: &mut Options,
    state: &mut State,
    config: &wm_core::config::Config,
) {
    let Some(active) = parts.session.as_ref() else {
        options.reload_hdr(config);
        return;
    };

    let held = options.runtime_hdr;
    let rollback = candidate(
        parts.devices,
        active,
        options,
        Some(Request::from(active.plan.color.hdr.is_some())),
    );
    options.reload_hdr(config);
    let planned = rollback.and_then(|rollback| {
        let plan = candidate(parts.devices, active, options, None)?;

        Ok((!plan.color.same_signalling(&active.plan.color)).then_some((plan, rollback)))
    });

    let swapped = match planned {
        Ok(Some((plan, rollback))) => swap(parts, options, state, plan, rollback),
        Ok(None) => Ok(()),
        Err(reason) => Err(reason),
    };

    if let Err(reason) = swapped {
        options.runtime_hdr = held;
        stilra_log::warn!("kms", "config reload kept the HDR signalling: {reason}");
    }
}

fn same_size(plan: &Plan, state: &State) -> Result<(), String> {
    if (i32::from(plan.mode.hdisplay), i32::from(plan.mode.vdisplay)) != (state.w, state.h) {
        return Err("display size changed".into());
    }

    Ok(())
}

fn same_output(active: (u32, u32), plans: [(u32, u32); 2]) -> Result<(), String> {
    if plans.into_iter().any(|output| output != active) {
        return Err("display connector or CRTC changed".into());
    }
    Ok(())
}

/// Replaces the active session by one running `plan`; when that fails, by `rollback`.
fn swap(
    parts: &mut Parts<'_, '_>,
    options: &mut Options,
    state: &mut State,
    plan: Plan,
    rollback: Plan,
) -> Result<(), String> {
    same_size(&plan, state)?;
    let active = parts.session.as_ref().ok_or("display not active")?;
    let output = |plan: &Plan| (plan.connector, plan.crtc);
    same_output(output(&active.plan), [output(&plan), output(&rollback)])?;
    let old = super::pause::take_after_pause(parts.session, |old| {
        old.pause_for_replacement(state)
            .map_err(|error| error.to_string())
    })?;
    state.retire_scanout(&old.plan.card);
    state.planes = None;
    drop(old);

    if let Err(error) = start(parts, options, state, plan) {
        start(parts, options, state, rollback)
            .map_err(|lost| format!("{error}; restoring the previous mode failed: {lost}"))?;
        return Err(error);
    }

    state
        .trace
        .push(crate::trace::Event::Number("kms-hdr-switch", state.seq));
    Ok(())
}
