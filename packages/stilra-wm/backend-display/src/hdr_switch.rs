//! Runtime HDR on/off: prepare display resources, then replace them in place.

use crate::start::{PreparedPlanes, Start as _};
use crate::{Display, disarm_for_replacement};
use std::{cell::RefCell, io, ops::DerefMut, os::fd::AsFd};
use stilra_sys::event::{Poll, StallWatchdog};
use wm_backend_kms::{devices::Devices, head::Head, prepared::Prepared};
use wm_kms_plan::plan::{Options, Plan, hdr::Request};
use wm_render::color_announce::ColorState as _;
use wm_render::views::{ViewsState as _, frame::ViewsFrameState as _};
use wm_settings::config::HdrMode;
use wm_state::State;

pub struct Parts<'a, 'k, S> {
    pub devices: &'k RefCell<Devices>,
    pub session: &'a mut Option<S>,
}

impl<'a, 'k, S: DerefMut<Target = Display<'k>>> Parts<'a, 'k, S> {
    /// `None` without KMS (`devices` unset).
    pub fn new(
        devices: Option<&'k RefCell<Devices>>,
        session: &'a mut Option<S>,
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

/// Plans the monitor of `output` as if `on` were requested (`None`: as the options
/// resolve it); nothing is committed. The connector was already changed by the
/// active plan, so the restore values come from it, not from this discover.
fn candidate<'k, S: DerefMut<Target = Display<'k>>>(
    parts: &Parts<'_, 'k, S>,
    output: u32,
    options: &mut Options,
    state: &mut State,
    request: Option<Request>,
) -> Result<Plan, String> {
    let active = parts.session.as_ref().ok_or("display not active")?;

    if active.wait.active() {
        return Err("display not active".into());
    }

    let mut found = |options: &Options| active.planned_again(output, parts.devices, options, state);
    let plan = match request {
        Some(request) => options.with_request(request, found),
        None => found(options),
    };

    plan.map_err(|error| error.to_string())
}

impl Display<'_> {
    /// The monitor of `output` as `options` want it now.
    fn planned_again(
        &self,
        output: u32,
        devices: &RefCell<Devices>,
        options: &Options,
        state: &mut State,
    ) -> wm_kms_plan::plan::Result<Plan> {
        let head = self.head_of(output).ok_or("display not active")?;

        if !self.others.is_empty() {
            return self.replan((output, head.plan.mode), devices, options, state);
        }

        let fd = head.plan.card.as_fd().try_clone_to_owned()?;
        let mut plan = devices
            .borrow()
            .resume(options, fd, Some(head.plan.connector))?;
        plan.inherit_restore(&head.plan);

        Ok(plan)
    }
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

/// `Ok` when the monitor of `output` can enter HDR; else why not.
pub fn probe<'k, S: DerefMut<Target = Display<'k>>>(
    parts: &Parts<'_, 'k, S>,
    output: u32,
    options: &mut Options,
    state: &mut State,
) -> io::Result<()> {
    candidate(parts, output, options, state, Some(Request::On))
        .and_then(|plan| check(&plan, true))
        .map_err(io::Error::other)
}

/// Whether the monitor of `output` runs in HDR.
pub fn active<'k, S: DerefMut<Target = Display<'k>>>(session: Option<&S>, output: u32) -> bool {
    let head = session.and_then(|session| session.head_of(output));
    head.is_some_and(|head| head.plan.color.hdr.is_some())
}

/// Keep preparation separate from the infallible installation of ready resources.
pub fn stage<A, Ready>(
    active: &mut Option<A>,
    state: &mut State,
    prepare: impl FnOnce(&A, &State) -> Result<Ready, String>,
    disarm: impl FnOnce(&A) -> Result<(), String>,
    install: impl FnOnce(&mut A, &mut State, Ready),
) -> io::Result<()> {
    let held = active
        .as_mut()
        .ok_or_else(|| io::Error::other("display not active"))?;
    let ready = prepare(held, state).map_err(io::Error::other)?;
    disarm(held).map_err(io::Error::other)?;
    install(held, state, ready);
    Ok(())
}

/// Runs the monitor of `output` as `request` says, then `set` records it in the options.
/// The modeset happens only when the signalling changes; any refusal happens
/// before it and leaves the display and the options untouched.
fn apply<'k, S: DerefMut<Target = Display<'k>>>(
    parts: &mut Parts<'_, 'k, S>,
    output: u32,
    (options, state): (&mut Options, &mut State),
    request: Request,
    set: impl Fn(&mut Options, &str),
) -> Result<(), String> {
    let plan = candidate(parts, output, options, state, Some(request))?;

    if request == Request::On {
        check(&plan, true)?;
    }

    let running = &running(parts, output)?.plan;
    same_size(&plan, running)?;

    if plan.color.same_signalling(&running.color) {
        set(options, &plan.name);
        return Ok(());
    }

    let held = (options.runtime_hdr.clone(), options.hdr_engaged.clone());
    set(options, &plan.name);

    swap(parts, output, options, state, plan)
        .inspect_err(|_| (options.runtime_hdr, options.hdr_engaged) = held)
}

fn running<'a, 'k, S: DerefMut<Target = Display<'k>>>(
    parts: &'a Parts<'_, 'k, S>,
    output: u32,
) -> Result<&'a Head<'k>, String> {
    let session = parts.session.as_ref();
    let head = session.and_then(|session| session.head_of(output));

    head.ok_or_else(|| "display not active".into())
}

fn note_engaged(options: &mut Options, name: &str, engaged: bool) {
    if engaged {
        options.hdr_engaged.insert(name.to_owned());
    } else {
        options.hdr_engaged.remove(name);
    }
}

/// `stilra hdr on|auto|off`: the runtime mode of `output`. `content` is
/// whether HDR content is visible now; `auto` starts from it.
pub fn set_mode<'k, S: DerefMut<Target = Display<'k>>>(
    parts: &mut Parts<'_, 'k, S>,
    output: u32,
    (options, state): (&mut Options, &mut State),
    mode: HdrMode,
    content: bool,
) -> io::Result<()> {
    let engaged = mode == HdrMode::Auto && content;

    let request = match mode {
        HdrMode::On => Request::On,
        HdrMode::Off => Request::Off,
        HdrMode::Auto => Request::Content { engaged },
    };

    apply(parts, output, (options, state), request, |options, name| {
        options.runtime_hdr.insert(name.to_owned(), mode);
        note_engaged(options, name, engaged);
    })
    .map_err(io::Error::other)
}

/// `hdr = auto`: `output` enters (`on`) or leaves HDR signalling for content.
pub(crate) fn engage<'k, S: DerefMut<Target = Display<'k>>>(
    parts: &mut Parts<'_, 'k, S>,
    output: u32,
    options: &mut Options,
    state: &mut State,
    on: bool,
) -> Result<(), String> {
    let request = Request::Content { engaged: on };

    apply(parts, output, (options, state), request, |options, name| {
        note_engaged(options, name, on);
    })
}

/// Config reload: re-plans every monitor with the reloaded `hdr`, peak, min
/// and `hdr-metadata`, and modesets only those whose signalling changes. A refusal
/// keeps the previous signalling.
pub fn reload<'k, S: DerefMut<Target = Display<'k>>>(
    parts: &mut Parts<'_, 'k, S>,
    options: &mut Options,
    state: &mut State,
    config: &wm_settings::config::Config,
) {
    let held = options.runtime_hdr.clone();
    options.reload_hdr(config);

    let Some(active) = parts.session.as_ref() else {
        return;
    };
    let outputs: Vec<u32> = active.heads().map(|head| head.output).collect();

    for output in outputs {
        if let Err(reason) = reload_monitor(parts, output, options, state) {
            if let Ok(head) = running(parts, output)
                && let Some(&mode) = held.get(&head.plan.name)
            {
                options.runtime_hdr.insert(head.plan.name.clone(), mode);
            }

            stilra_log::warn!("kms", "config reload kept the HDR signalling: {reason}");
        }
    }
}

fn reload_monitor<'k, S: DerefMut<Target = Display<'k>>>(
    parts: &mut Parts<'_, 'k, S>,
    output: u32,
    options: &mut Options,
    state: &mut State,
) -> Result<(), String> {
    let plan = candidate(parts, output, options, state, None)?;

    if plan
        .color
        .same_signalling(&running(parts, output)?.plan.color)
    {
        return Ok(());
    }

    swap(parts, output, options, state, plan)
}

fn same_size(plan: &Plan, running: &Plan) -> Result<(), String> {
    let size = |plan: &Plan| (plan.mode.hdisplay, plan.mode.vdisplay);

    if size(plan) != size(running) {
        return Err("display size changed".into());
    }

    Ok(())
}

pub fn same_output(active: (u32, u32), output: (u32, u32)) -> io::Result<()> {
    if output != active {
        return Err(io::Error::other("display connector or CRTC changed"));
    }
    Ok(())
}

/// Prepares the replacement while the known-good output keeps every owner.
fn swap<'k, S: DerefMut<Target = Display<'k>>>(
    parts: &mut Parts<'_, 'k, S>,
    output: u32,
    options: &mut Options,
    state: &mut State,
    plan: Plan,
) -> Result<(), String> {
    let running = &running(parts, output)?.plan;
    same_size(&plan, running)?;
    let hardware = |plan: &Plan| (plan.connector, plan.crtc);
    same_output(hardware(running), hardware(&plan)).map_err(|error| error.to_string())?;
    let session = parts.session.as_ref().ok_or("display not active")?;
    let taken = session.overlays_beside(output, state);
    let options: &Options = options;
    let gone = "display not active";
    stage(
        parts.session,
        state,
        |active, state| {
            let mut plan = plan;
            // Same device and output: share the registered descriptor and property identity.
            plan.card = active.head.plan.card.clone();
            let planes = PreparedPlanes::beside(options, state.render.gpu.is_some(), &plan, &taken)
                .map_err(|error| error.to_string())?;
            let prepared = Prepared::new(plan).map_err(|error| error.to_string())?;
            if prepared.plan.color.hdr.is_some() {
                prepared.test_modeset().map_err(|error| error.to_string())?;
            }
            Ok((prepared, planes))
        },
        |active| {
            let head = active.head_of(output).ok_or(gone)?;
            disarm_for_replacement(head).map_err(|error| error.to_string())
        },
        |active, state, (prepared, planes)| {
            let Some(head) = active.head_of_mut(output) else {
                return;
            };

            state.in_view(output, |state| {
                head.install(prepared, state);
                planes.install(state);
                if wm_color_ops::output_color::stop(state).is_some() {
                    state.set_output_color(Default::default());
                }
                options.start_color(state, Some(&head.plan), "kms");
                state.dirty.add(state.drawn_area());
            });
        },
    )
    .map_err(|error| error.to_string())?;
    state.trace.push(wm_trace_model::Event::Number(
        "kms-hdr-switch",
        state.clock.seq,
    ));
    Ok(())
}
