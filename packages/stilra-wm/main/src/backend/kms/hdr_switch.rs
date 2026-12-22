//! Runtime HDR on/off: prepare display resources, then replace them in place.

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

#[cfg(feature = "unit-tests")]
mod tests;

pub(crate) struct Parts<'a, 'k> {
    pub devices: &'k RefCell<Devices>,
    pub session: &'a mut Option<Session<'k>>,
}

impl<'a, 'k> Parts<'a, 'k> {
    /// `None` without KMS (`devices` unset).
    pub(crate) fn new(
        devices: Option<&'k RefCell<Devices>>,
        session: &'a mut Option<Session<'k>>,
        _poll: &'k Poll,
        watchdog: Option<&'k StallWatchdog>,
    ) -> Option<Self> {
        watchdog?;
        Some(Self {
            devices: devices?,
            session,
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
    if active.wait.active() {
        return Err("display not active".into());
    }

    let fd = active
        .head
        .plan
        .card
        .as_fd()
        .try_clone_to_owned()
        .map_err(|error| error.to_string())?;
    let connector = Some(active.head.plan.connector);
    let plan = match request {
        Some(request) => options.with_request(request, |options| {
            devices.borrow().resume(options, fd, connector)
        }),
        None => devices.borrow().resume(options, fd, connector),
    };

    let mut plan = plan.map_err(|error| error.to_string())?;
    plan.inherit_restore(&active.head.plan);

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

/// Whether the active session drives HDR.
pub(crate) fn active(session: Option<&Session<'_>>) -> bool {
    session.is_some_and(|session| session.head.plan.color.hdr.is_some())
}

/// DRM connector name (`DP-1`) of the active session.
pub(crate) fn connector(session: Option<&Session<'_>>) -> Option<String> {
    session.map(|session| session.head.plan.name.clone())
}

/// Keep preparation separate from the infallible installation of ready resources.
fn stage<A, Ready>(
    active: &mut Option<A>,
    state: &mut State,
    prepare: impl FnOnce(&A, &State) -> Result<Ready, String>,
    disarm: impl FnOnce(&A) -> Result<(), String>,
    install: impl FnOnce(&mut A, &mut State, Ready),
) -> Result<(), String> {
    let held = active.as_mut().ok_or("display not active")?;
    let ready = prepare(held, state)?;
    disarm(held)?;
    install(held, state, ready);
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

    if plan.color.same_signalling(&active.head.plan.color) {
        set(options);
        return Ok(());
    }

    let held = (options.runtime_hdr, options.hdr_engaged);
    set(options);

    swap(parts, options, state, plan)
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
    wm_profile_report::frames::gauges::request(wm_profile_report::frames::gauges::MODE_CHANGE);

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
    options.reload_hdr(config);
    let planned = candidate(parts.devices, active, options, None)
        .map(|plan| (!plan.color.same_signalling(&active.head.plan.color)).then_some(plan));

    let swapped = match planned {
        Ok(Some(plan)) => swap(parts, options, state, plan),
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

fn same_output(active: (u32, u32), output: (u32, u32)) -> Result<(), String> {
    if output != active {
        return Err("display connector or CRTC changed".into());
    }
    Ok(())
}

/// Prepares the replacement while the known-good output keeps every owner.
fn swap(
    parts: &mut Parts<'_, '_>,
    options: &mut Options,
    state: &mut State,
    plan: Plan,
) -> Result<(), String> {
    same_size(&plan, state)?;
    let active = parts.session.as_ref().ok_or("display not active")?;
    let output = |plan: &Plan| (plan.connector, plan.crtc);
    same_output(output(&active.head.plan), output(&plan))?;
    let options: &Options = options;
    stage(
        parts.session,
        state,
        |active, state| {
            let mut plan = plan;
            // Same device and output: share the registered descriptor and property identity.
            plan.card = active.head.plan.card.clone();
            let planes =
                super::start::PreparedPlanes::new(options, state.render.gpu.is_some(), &plan)
                    .map_err(|error| error.to_string())?;
            let prepared =
                super::prepared::Prepared::new(plan).map_err(|error| error.to_string())?;
            if prepared.plan.color.hdr.is_some() {
                prepared.test_modeset().map_err(|error| error.to_string())?;
            }
            Ok((prepared, planes))
        },
        |active| {
            active
                .head
                .disarm_for_replacement()
                .map_err(|error| error.to_string())
        },
        |active, state, (prepared, planes)| {
            active.head.install(prepared, state);
            planes.install(state);
            if state.render.output_color.take().is_some() {
                state.set_output_color(Default::default());
            }
            options.start_color(state, Some(&active.head.plan), "kms");
            state.dirty.add(state.bounds());
        },
    )?;
    state.trace.push(crate::trace::Event::Number(
        "kms-hdr-switch",
        state.clock.seq,
    ));
    Ok(())
}
