//! Runtime HDR on/off: one modeset through the pause and resume path.

use super::{
    Session,
    devices::Devices,
    plan::{Options, Plan},
};

use crate::state::State;
use std::{cell::RefCell, os::fd::AsFd};
use stilra_sys::event::{Poll, StallWatchdog};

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

/// Plans the active connector as if `on` were requested; nothing is committed.
fn candidate(
    devices: &RefCell<Devices>,
    active: &Session<'_>,
    options: &mut Options,
    on: bool,
) -> Result<Plan, String> {
    let fd = active
        .plan
        .card
        .as_fd()
        .try_clone_to_owned()
        .map_err(|error| error.to_string())?;
    let previous = options.runtime_hdr.replace(on);
    let plan = devices.borrow().resume(options, fd);
    options.runtime_hdr = previous;
    plan.map_err(|error| error.to_string())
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
    check(&candidate(devices, active, options, true)?, true)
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

    if state.output_color.take().is_some() {
        state.set_output_color(Default::default());
    }

    options.start_color(state, Some(&plan), "kms", 1);
    let mut session = Session::new(plan, parts.devices, parts.poll, parts.watchdog)
        .map_err(|error| error.to_string())?;
    session
        .open_inputs(state)
        .map_err(|error| error.to_string())?;
    *parts.session = Some(session);
    state.dirty.add(state.bounds());
    Ok(())
}

/// Switch the active output to HDR (`on`) or SDR. Any refusal happens before
/// the modeset and leaves the display untouched.
pub(crate) fn switch(
    parts: &mut Parts<'_, '_>,
    options: &mut Options,
    state: &mut State,
    on: bool,
) -> Result<(), String> {
    let active = parts.session.as_ref().ok_or("display not active")?;

    if active.plan.color.hdr.is_some() == on {
        return Ok(());
    }

    let plan = candidate(parts.devices, active, options, on)?;
    check(&plan, on)?;

    if (i32::from(plan.mode.hdisplay), i32::from(plan.mode.vdisplay)) != (state.w, state.h) {
        return Err("display size changed".into());
    }

    let rollback = candidate(parts.devices, active, options, !on)?;
    let mut old = parts.session.take().ok_or("display not active")?;
    old.pause(state, true).map_err(|error| error.to_string())?;
    state.scanout = None;
    state.planes = None;
    drop(old);
    options.runtime_hdr = Some(on);

    if let Err(error) = start(parts, options, state, plan) {
        options.runtime_hdr = Some(!on);
        start(parts, options, state, rollback)
            .map_err(|lost| format!("{error}; restoring the previous mode failed: {lost}"))?;
        return Err(error);
    }

    state
        .trace
        .push(crate::trace::Event::Number("kms-hdr-switch", state.seq));
    Ok(())
}
