//! `xdg_system_bell_v1`: a client rings the system bell.
use crate::handlers::*;
use crate::user_data::Data;
use stilra_sys::{event::Timer, time::monotonic_ns};
use wayland_protocols::xdg::system_bell::v1::server::xdg_system_bell_v1 as bell;
use wm_links::contracts::SessionSystemBellState as _;
use wm_ops_base::session::notice::SessionNoticeState as _;
use wm_trace_model::Event;
use wm_window::outputs::output_at;

pub const TOKEN: u64 = (1 << 57) + 1;

pub fn configure_bell_flash(state: &mut State, enabled: bool) {
    if !enabled {
        clear_bell_flash(state);
    }

    state.overlays.bell.enabled = enabled;
}

pub fn flash_bell(state: &mut State, surface: Option<u32>) -> std::io::Result<()> {
    if !state.overlays.bell.enabled
        || state.session.lock.locked()
        || state.session.greeter
        || state.overlays.bell.output.is_some()
    {
        return Ok(());
    }

    let monitor = surface
        .and_then(|id| state.surfaces.iter().find(|surface| surface.id == id))
        .and_then(|surface| surface.rect)
        .map_or_else(
            || state.model.focused_monitor(),
            |rect| {
                output_at(
                    state,
                    (
                        f64::from(rect.x + rect.w / 2),
                        f64::from(rect.y + rect.h / 2),
                    ),
                )
            },
        );
    let Some(output) = state.outputs.get(monitor) else {
        return Ok(());
    };

    if state.overlays.bell.timer.is_none() {
        let timer = Timer::registered(&state.sync.poll, TOKEN)?;
        state.overlays.bell.timer = Some(timer);
    }

    let deadline = monotonic_ns().saturating_add(state.overlays.bell.duration_ns);
    state
        .overlays
        .bell
        .timer
        .as_ref()
        .expect("the bell timer was registered above")
        .set_at(deadline)?;
    let rect = output.canvas;
    state.overlays.bell.output = Some(output.id);
    state.dirty.add(rect);

    Ok(())
}

pub fn clear_bell_flash(state: &mut State) {
    if let Some(rect) = state.bell_flash_rect() {
        state.dirty.add(rect);
    }

    state.overlays.bell.output = None;
}

pub fn expire_overlay(state: &mut State, token: u64) -> std::io::Result<()> {
    if token != TOKEN {
        return state.expire_notice();
    }

    if let Some(timer) = &state.overlays.bell.timer
        && !timer.expired()?
    {
        return Ok(());
    }

    clear_bell_flash(state);

    Ok(())
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, bell::XdgSystemBellV1, _>(1, Data(()));
}

restricted!(bell::XdgSystemBellV1);

requests!(
    bell::XdgSystemBellV1,
    Data<()>,
    |state, object, req, _data, _init| {
        let bell::Request::Ring { surface } = req else {
            return;
        };

        if state.session.lock.locked() || state.session.greeter {
            return;
        }

        let Some(client) = object.client() else {
            return;
        };

        if !wm_dispatch_base::security_context::unrestricted(&client) {
            return;
        }

        let focused = state
            .focused
            .as_ref()
            .is_some_and(|focused| focused.id().same_client_as(&object.id()));

        if state.focused.is_some() && !focused {
            return;
        }

        let surface = surface.and_then(|surface| state.surface_mut(&surface).map(|s| s.id));
        state.trace.push(Event::Protocol(
            wm_trace_model::protocol::ProtocolEvent::Bell { surface },
        ));

        if let Err(error) = flash_bell(state, surface) {
            stilra_log::warn!("app", "wm: bell flash failed: {error}");
        }

        if let Err(error) = state.session.programs.ring_bell() {
            stilra_log::warn!("app", "wm: bell command failed: {error}");
        }
    }
);
