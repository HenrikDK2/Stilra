//! Lives in `wm_proto_base`; its tests need the whole compositor.
pub(crate) use wm_proto_base::handlers::session::system_bell::*;

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use crate::render::direct::DirectState;
    use crate::state::State;
    use crate::state::contracts::SessionLockPresentedState as _;
    use crate::state::contracts::SessionSystemBellState as _;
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
