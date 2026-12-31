//! `xdg_system_bell_v1`: a client rings the system bell.
use crate::handlers::user_data::Data;
use crate::handlers::*;
use crate::trace::Event;
use stilra_sys::{event::Timer, time::monotonic_ns};
use wayland_protocols::xdg::system_bell::v1::server::xdg_system_bell_v1 as bell;
use wm_core::layout::Rect;

pub(crate) const TOKEN: u64 = (1 << 57) + 1;

pub(crate) struct Flash {
    enabled: bool,
    timer: Option<Timer>,
    output: Option<u32>,
    pub(crate) duration_ns: u64,
}

impl Default for Flash {
    fn default() -> Self {
        Self {
            enabled: false,
            timer: None,
            output: None,
            duration_ns: 100_000_000,
        }
    }
}

impl State {
    pub(crate) fn configure_bell_flash(&mut self, enabled: bool) {
        if !enabled {
            self.clear_bell_flash();
        }

        self.overlays.bell.enabled = enabled;
    }

    pub(crate) fn bell_flash_rect(&self) -> Option<Rect> {
        let id = self.overlays.bell.output?;
        self.outputs
            .iter()
            .find(|output| output.id == id)
            .map(|output| output.canvas)
    }

    fn flash_bell(&mut self, surface: Option<u32>) -> std::io::Result<()> {
        if !self.overlays.bell.enabled
            || self.session.lock.locked()
            || self.session.greeter
            || self.overlays.bell.output.is_some()
        {
            return Ok(());
        }

        let monitor = surface
            .and_then(|id| self.surfaces.iter().find(|surface| surface.id == id))
            .and_then(|surface| surface.rect)
            .map_or_else(
                || self.model.focused_monitor(),
                |rect| {
                    self.output_at((
                        f64::from(rect.x + rect.w / 2),
                        f64::from(rect.y + rect.h / 2),
                    ))
                },
            );
        let Some(output) = self.outputs.get(monitor) else {
            return Ok(());
        };

        if self.overlays.bell.timer.is_none() {
            let timer = Timer::registered(&self.sync.poll, TOKEN)?;
            self.overlays.bell.timer = Some(timer);
        }

        let deadline = monotonic_ns().saturating_add(self.overlays.bell.duration_ns);
        self.overlays
            .bell
            .timer
            .as_ref()
            .unwrap()
            .set_at(deadline)?;
        let rect = output.canvas;
        self.overlays.bell.output = Some(output.id);
        self.dirty.add(rect);

        Ok(())
    }

    pub(crate) fn clear_bell_flash(&mut self) {
        if let Some(rect) = self.bell_flash_rect() {
            self.dirty.add(rect);
        }

        self.overlays.bell.output = None;
    }

    pub(crate) fn expire_overlay(&mut self, token: u64) -> std::io::Result<()> {
        if token != TOKEN {
            return self.expire_notice();
        }

        if let Some(timer) = &self.overlays.bell.timer
            && !timer.expired()?
        {
            return Ok(());
        }

        self.clear_bell_flash();

        Ok(())
    }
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

        if let Err(error) = state.flash_bell(surface) {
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
    use crate::capture::policy::Origin;
    use crate::capture::policy::Sandbox;
    use crate::testing::{PassHarness, peer};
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
        state.configure_bell_flash(true);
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
