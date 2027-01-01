//! `xdg_system_bell_v1`: a client rings the system bell.
use crate::{
    handlers::*, output::outputs::output_at, session::notice::SessionNoticeState as _,
    state::access::AccessState as _, trace::Event, user_data::Data,
};
use stilra_sys::{event::Timer, time::monotonic_ns};
use wayland_protocols::xdg::system_bell::v1::server::xdg_system_bell_v1 as bell;
use wm_core::layout::Rect;

pub(crate) const TOKEN: u64 = (1 << 57) + 1;

pub(crate) fn configure_bell_flash(state: &mut State, enabled: bool) {
    if !enabled {
        clear_bell_flash(state);
    }

    state.overlays.bell.enabled = enabled;
}

/// Behaviour of [`State`] for this module.
pub(crate) trait SessionSystemBellState: Sized {
    fn bell_flash_rect(&self) -> Option<Rect>;
}

impl SessionSystemBellState for State {
    fn bell_flash_rect(&self) -> Option<Rect> {
        let id = self.overlays.bell.output?;
        self.outputs
            .iter()
            .find(|output| output.id == id)
            .map(|output| output.canvas)
    }
}

fn flash_bell(state: &mut State, surface: Option<u32>) -> std::io::Result<()> {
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
        .unwrap()
        .set_at(deadline)?;
    let rect = output.canvas;
    state.overlays.bell.output = Some(output.id);
    state.dirty.add(rect);

    Ok(())
}

pub(crate) fn clear_bell_flash(state: &mut State) {
    if let Some(rect) = state.bell_flash_rect() {
        state.dirty.add(rect);
    }

    state.overlays.bell.output = None;
}

pub(crate) fn expire_overlay(state: &mut State, token: u64) -> std::io::Result<()> {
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

        if !crate::handlers::session::security_context::unrestricted(&client) {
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
            crate::trace::protocol::ProtocolEvent::Bell { surface },
        ));

        if let Err(error) = flash_bell(state, surface) {
            stilra_log::warn!("app", "wm: bell flash failed: {error}");
        }

        if let Err(error) = state.session.programs.ring_bell() {
            stilra_log::warn!("app", "wm: bell command failed: {error}");
        }
    }
);

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use crate::handlers::session::session_lock::presented::SessionLockPresentedState as _;
    use crate::render::direct::DirectState;
    use crate::{
        capture::policy::{Origin, Sandbox},
        testing::{PassHarness, peer},
    };
    use std::{collections::BTreeMap, os::unix::net::UnixStream, sync::Arc};
    use stilra_wlclient::noop_core;
    use wayland_client::protocol::{wl_compositor::WlCompositor, wl_surface::WlSurface};
    use wayland_protocols::{
        ext::session_lock::v1::client::{
            ext_session_lock_manager_v1::ExtSessionLockManagerV1 as LockManager,
            ext_session_lock_v1::ExtSessionLockV1 as Lock,
        },
        xdg::system_bell::v1::client::xdg_system_bell_v1::XdgSystemBellV1,
    };

    #[derive(Default)]
    struct Probe {
        globals: BTreeMap<String, u32>,
    }

    peer::record_globals!(Probe);
    noop_core!(Probe: WlCompositor, WlSurface, XdgSystemBellV1, LockManager, Lock);

    #[stilra_unit::test]
    fn system_bell_blocked_for_sandboxed_unfocused_locked_and_greeter() {
        let (harness, stream_a) = PassHarness::new(false);
        let (mut display, mut state) = harness.into_parts();
        configure_bell_flash(&mut state, true);
        let stream_b = peer::connect(&display, &state.consent.policy);
        let (server_s, stream_s) = UnixStream::pair().unwrap();
        let sandbox = Arc::new(Sandbox {
            engine: "test".into(),
            app_id: "org.test.Sandbox".into(),
            instance_id: "1".into(),
        });
        let origin_s = Origin::new(&server_s, &state.consent.policy).sandboxed(sandbox);
        display
            .handle()
            .insert_client(server_s, Arc::new(origin_s))
            .unwrap();

        let mut peer_a = peer::Peer::<Probe>::new(stream_a);
        let mut peer_b = peer::Peer::<Probe>::new(stream_b);
        let mut peer_s = peer::Peer::<Probe>::new(stream_s);
        let mut pump = |a: &mut peer::Peer<Probe>,
                        b: &mut peer::Peer<Probe>,
                        s: &mut peer::Peer<Probe>,
                        st: &mut State| {
            a.dispatch();
            b.dispatch();
            s.dispatch();
            display.dispatch_clients(st).unwrap();
            display.flush_clients().unwrap();
            a.dispatch();
            b.dispatch();
            s.dispatch();
        };
        pump(&mut peer_a, &mut peer_b, &mut peer_s, &mut state);

        // 1) Sandboxed client must not even see xdg_system_bell_v1.
        assert!(
            !peer_s.probe.globals.contains_key("xdg_system_bell_v1"),
            "sandboxed client must not see xdg_system_bell_v1"
        );

        let comp_a: WlCompositor = peer_a.bind_default();
        let _surf_a = comp_a.create_surface(&peer_a.queue.handle(), ());
        let bell_a: XdgSystemBellV1 = peer_a.bind_default();
        let bell_b: XdgSystemBellV1 = peer_b.bind_default();
        pump(&mut peer_a, &mut peer_b, &mut peer_s, &mut state);

        // Focus client A's surface.
        let obj_a = state.surfaces[0].obj.clone();
        state.focused = Some(obj_a);

        // 2) Unfocused client B cannot ring the bell while A has focus.
        bell_b.ring(None);
        pump(&mut peer_a, &mut peer_b, &mut peer_s, &mut state);
        assert!(
            state.bell_flash_rect().is_none(),
            "unfocused client must be blocked"
        );

        // 3) Locked session blocks even the focused client.
        let lock = peer_a
            .bind_default::<LockManager>()
            .lock(&peer_a.queue.handle(), ());
        pump(&mut peer_a, &mut peer_b, &mut peer_s, &mut state);
        assert!(state.session.lock.locked());
        bell_a.ring(None);
        pump(&mut peer_a, &mut peer_b, &mut peer_s, &mut state);
        assert!(
            state.bell_flash_rect().is_none(),
            "locked session must block bell"
        );
        state.prepare_present();
        state.clock.seq += 1;
        let seq = state.clock.seq;
        state.lock_frame_shown(seq);
        pump(&mut peer_a, &mut peer_b, &mut peer_s, &mut state);
        lock.unlock_and_destroy();
        pump(&mut peer_a, &mut peer_b, &mut peer_s, &mut state);
        assert!(!state.session.lock.locked());

        // Restore focus to A after unlock.
        let obj_a = state.surfaces[0].obj.clone();
        state.focused = Some(obj_a);

        // 4) Greeter blocks bell.
        state.session.greeter = true;
        bell_a.ring(None);
        pump(&mut peer_a, &mut peer_b, &mut peer_s, &mut state);
        assert!(state.bell_flash_rect().is_none(), "greeter must block bell");
        state.session.greeter = false;

        // 5) Unlocked, non-greeter, unrestricted focused client succeeds.
        bell_a.ring(None);
        pump(&mut peer_a, &mut peer_b, &mut peer_s, &mut state);
        assert!(
            state.bell_flash_rect().is_some(),
            "focused unrestricted client should ring bell when unlocked"
        );
    }
}
