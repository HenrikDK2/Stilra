//! A client's tokens cannot push out the ones the compositor issued, and are capped.
use super::*;

fn client(n: u64) -> Option<u64> {
    Some(n)
}

#[stilra_unit::test]
fn client_tokens_never_evict_compositor_tokens() {
    let mut activation = Activation::default();
    let launch = activation.issue(true);

    for _ in 0..1000 {
        activation.issue_owned(true, client(1));
    }

    assert!(activation.redeem(&launch), "the launch token survived");
}

#[stilra_unit::test]
fn one_client_holds_a_bounded_number_of_tokens() {
    let mut activation = Activation::default();
    let first = activation.issue_owned(true, client(1));

    for _ in 0..CLIENT_TOKENS * 4 {
        activation.issue_owned(true, client(1));
    }

    let held = activation
        .issued
        .iter()
        .filter(|issued| issued.owner == client(1))
        .count();
    assert!(held <= CLIENT_TOKENS + 1, "{held} tokens held");
    assert!(!activation.redeem(&first), "its oldest token was forgotten");
}

mod security_tests {
    use super::*;
    use crate::handlers::dnd_grab::Grab;
    use crate::testing::{PassHarness, peer};
    use std::collections::BTreeMap;
    use stilra_wlclient::noop_core;
    use wayland_client::{
        Connection, Dispatch, QueueHandle,
        protocol::{wl_compositor::WlCompositor, wl_seat::WlSeat, wl_surface::WlSurface},
    };
    use wayland_protocols::{
        ext::session_lock::v1::client::{
            ext_session_lock_manager_v1::ExtSessionLockManagerV1 as LockManager,
            ext_session_lock_v1::ExtSessionLockV1 as Lock,
        },
        xdg::{
            activation::v1::client::{
                xdg_activation_token_v1::{self as client_token, XdgActivationTokenV1},
                xdg_activation_v1::XdgActivationV1,
            },
            shell::client::{
                xdg_surface::XdgSurface, xdg_toplevel::XdgToplevel, xdg_wm_base::XdgWmBase,
            },
        },
    };
    use wayland_protocols_wlr::foreign_toplevel::v1::client::{
        zwlr_foreign_toplevel_handle_v1::ZwlrForeignToplevelHandleV1 as WlrHandle,
        zwlr_foreign_toplevel_manager_v1::{
            self as wlr_manager, ZwlrForeignToplevelManagerV1 as WlrManager,
        },
    };
    use wm_core::{config::Config, keymap::Mods};

    #[derive(Default)]
    struct Probe {
        globals: BTreeMap<String, u32>,
        tokens: Vec<String>,
        wlr_handles: Vec<WlrHandle>,
    }

    peer::record_globals!(Probe);
    noop_core!(
        Probe: WlCompositor, WlSurface, WlSeat, XdgWmBase, XdgSurface, XdgToplevel,
        XdgActivationV1, WlrHandle, LockManager, Lock
    );

    impl Dispatch<XdgActivationTokenV1, ()> for Probe {
        fn event(
            state: &mut Self,
            _: &XdgActivationTokenV1,
            event: client_token::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let client_token::Event::Done { token } = event {
                state.tokens.push(token);
            }
        }
    }

    impl Dispatch<WlrManager, ()> for Probe {
        fn event(
            state: &mut Self,
            _: &WlrManager,
            event: wlr_manager::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let wlr_manager::Event::Toplevel { toplevel } = event {
                state.wlr_handles.push(toplevel);
            }
        }

        wayland_client::event_created_child!(Probe, WlrManager, [
            wlr_manager::EVT_TOPLEVEL_OPCODE => (WlrHandle, ()),
        ]);
    }

    fn create_toplevel(
        peer: &peer::Peer<Probe>,
    ) -> (WlSurface, XdgSurface, XdgToplevel, XdgActivationV1, WlSeat) {
        let q = peer.queue.handle();
        let compositor: WlCompositor = peer.bind_default();
        let wm_base: XdgWmBase = peer.bind_default();
        let activation: XdgActivationV1 = peer.bind_default();
        let seat: WlSeat = peer.bind_default();
        let surface = compositor.create_surface(&q, ());
        let xdg = wm_base.get_xdg_surface(&surface, &q, ());
        let toplevel = xdg.get_toplevel(&q, ());
        (surface, xdg, toplevel, activation, seat)
    }

    #[stilra_unit::test]
    fn hover_enter_serial_cannot_steal_focus_but_press_serial_succeeds() {
        let (harness, stream_a) = PassHarness::new(false);
        let (mut display, mut state) = harness.into_parts();
        let stream_b = peer::connect(&display, &state.consent.policy);
        let mut peer_a = peer::Peer::<Probe>::new(stream_a);
        let mut peer_b = peer::Peer::<Probe>::new(stream_b);
        let mut pump = |a: &mut peer::Peer<Probe>, b: &mut peer::Peer<Probe>, s: &mut State| {
            a.dispatch();
            b.dispatch();
            display.dispatch_clients(s).unwrap();
            display.flush_clients().unwrap();
            a.dispatch();
            b.dispatch();
        };
        pump(&mut peer_a, &mut peer_b, &mut state);

        let (_sa, _xa, _ta, _act_a, _seat_a) = create_toplevel(&peer_a);
        let (sb, _xb, _tb, act_b, seat_b) = create_toplevel(&peer_b);
        pump(&mut peer_a, &mut peer_b, &mut state);

        assert_eq!(state.surfaces.len(), 2);
        let id_a = state.surfaces[0].id;
        let id_b = state.surfaces[1].id;
        let obj_a = state.surfaces[0].obj.clone();
        let obj_b = state.surfaces[1].obj.clone();
        state.model.insert_with_geometry(id_a, None, None);
        state.model.insert_with_geometry(id_b, None, None);
        for s in &mut state.surfaces {
            s.mapped = true;
            s.image.w = 200;
            s.image.h = 200;
        }
        state.model.focus(id_a);
        state.arrange();
        assert_eq!(state.focused.as_ref(), Some(&obj_a));

        // Simulate passive pointer hover over unfocused window B (wl_pointer.enter bumps serial,
        // no grab_press recorded for B).
        state.serial = state.serial.wrapping_add(1);
        let enter_serial = state.serial;
        state.pointer.hover.over = Some(obj_b.clone());

        let tok_hover = act_b.get_activation_token(&peer_b.queue.handle(), ());
        tok_hover.set_serial(enter_serial, &seat_b);
        tok_hover.set_surface(&sb);
        tok_hover.commit();
        pump(&mut peer_a, &mut peer_b, &mut state);

        let hover_token = peer_b.probe.tokens.pop().expect("token done");
        act_b.activate(hover_token, &sb);
        pump(&mut peer_a, &mut peer_b, &mut state);
        assert_eq!(
            state.focused.as_ref(),
            Some(&obj_a),
            "passive wl_pointer.enter serial must not steal focus"
        );
        assert!(
            state.shell.activation.is_urgent(id_b),
            "rejected activation should only mark urgency"
        );

        // Now record a real pointer press on B: its exact serial must be accepted.
        state.serial = state.serial.wrapping_add(1);
        let press_serial = state.serial;
        state.record_grab(obj_b.clone(), Grab::Pointer(0x110));

        let tok_press = act_b.get_activation_token(&peer_b.queue.handle(), ());
        tok_press.set_serial(press_serial, &seat_b);
        tok_press.commit();
        pump(&mut peer_a, &mut peer_b, &mut state);

        let press_token = peer_b.probe.tokens.pop().expect("token done");
        act_b.activate(press_token, &sb);
        pump(&mut peer_a, &mut peer_b, &mut state);
        assert_eq!(
            state.focused.as_ref(),
            Some(&obj_b),
            "real press serial must activate window B"
        );

        // Compositor-driven focus change (e.g. Super+N / Alt+Tab) moves focus back to A
        // and clears hover on B without replacing `grab_press` (which still holds B's press).
        // B's stale press serial must now be rejected.
        state.pointer.hover.over = None;
        state.model.focus(id_a);
        state.arrange();
        assert_eq!(state.focused.as_ref(), Some(&obj_a));

        let tok_stale = act_b.get_activation_token(&peer_b.queue.handle(), ());
        tok_stale.set_serial(press_serial, &seat_b);
        tok_stale.commit();
        pump(&mut peer_a, &mut peer_b, &mut state);

        let stale_token = peer_b.probe.tokens.pop().expect("token done");
        act_b.activate(stale_token, &sb);
        pump(&mut peer_a, &mut peer_b, &mut state);
        assert_eq!(
            state.focused.as_ref(),
            Some(&obj_a),
            "stale press serial must not steal focus after compositor-driven focus change"
        );
    }

    #[stilra_unit::test]
    fn activation_and_foreign_toplevel_requests_blocked_while_locked() {
        let (harness, stream) = PassHarness::new(false);
        let (mut display, mut state) = harness.into_parts();
        let path = std::env::current_exe().unwrap();
        let config = Config::parse(
            &format!("app {} {{\n panel-control = allow\n}}\n", path.display()),
            Mods::SUPER,
        )
        .unwrap();
        state.apply_apps(config.apps, Default::default());

        let dh = display.handle();
        let mut client = peer::Peer::<Probe>::new(stream);
        let mut pump = |c: &mut peer::Peer<Probe>, s: &mut State| {
            c.dispatch();
            display.dispatch_clients(s).unwrap();
            display.flush_clients().unwrap();
            c.dispatch();
        };
        pump(&mut client, &mut state);

        let (sa, _xa, _ta, act, _seat) = create_toplevel(&client);
        let (sb, _xb, _tb, _act2, _seat2) = create_toplevel(&client);
        let _wlr: WlrManager = client.bind(3);
        pump(&mut client, &mut state);

        let id_a = state.surfaces[0].id;
        let id_b = state.surfaces[1].id;
        state.model.insert_with_geometry(id_a, None, None);
        state.switch_workspace(1);
        state.model.insert_with_geometry(id_b, None, None);
        state.switch_workspace(0);
        for s in &mut state.surfaces {
            s.mapped = true;
            s.image.w = 200;
            s.image.h = 200;
        }
        state.model.focus(id_a);
        state.arrange();
        state.flush_foreign(&dh);
        pump(&mut client, &mut state);
        assert_eq!(client.probe.wlr_handles.len(), 2);

        // Mint a valid pre-lock token while unlocked.
        let pre_lock_token = state.shell.activation.issue(true);

        // Lock session via real ext_session_lock_manager_v1.
        let _lock = client
            .bind_default::<LockManager>()
            .lock(&client.queue.handle(), ());
        pump(&mut client, &mut state);
        assert!(state.session.lock.locked());
        assert_eq!(state.model.active_workspace(), 0);

        // 1) Token minted while locked must be invalid.
        let tok_locked = act.get_activation_token(&client.queue.handle(), ());
        tok_locked.set_surface(&sa);
        tok_locked.commit();
        pump(&mut client, &mut state);
        let locked_token = client.probe.tokens.pop().expect("token done");
        assert!(
            !state.shell.activation.redeem(&locked_token),
            "token minted while locked must be invalid"
        );

        // 2) Redeeming a valid pre-lock token or invalid token while locked must not
        //    consume the token, set urgency, or mutate behind-lock state.
        act.activate(pre_lock_token.clone(), &sb);
        act.activate("invalid-while-locked".into(), &sb);
        pump(&mut client, &mut state);
        assert_eq!(
            state.model.active_workspace(),
            0,
            "activation while locked must not switch workspace"
        );
        assert_eq!(state.model.current(), Some(id_a));
        assert!(
            !state.shell.activation.is_urgent(id_b),
            "activation while locked must not mark urgency"
        );
        assert!(
            state.shell.activation.redeem(&pre_lock_token),
            "pre-lock token must not be consumed while locked"
        );

        // 3) Trusted panel foreign toplevel requests while locked must be blocked.
        let handle_b = &client.probe.wlr_handles[1];
        handle_b.activate(&client.bind_default::<WlSeat>());
        handle_b.set_minimized();
        handle_b.set_fullscreen(None);
        handle_b.set_maximized();
        pump(&mut client, &mut state);
        assert_eq!(
            state.model.active_workspace(),
            0,
            "WlrHandle::Activate while locked must not switch workspace"
        );
        assert!(!state.model.minimized(id_b));
        assert!(!state.model.fullscreen(id_b));
        assert!(!state.model.floating(id_b));

        // 4) Direct activate_toplevel while locked must also be a no-op.
        state.activate_toplevel(id_b);
        assert_eq!(state.model.active_workspace(), 0);
        assert_eq!(state.model.current(), Some(id_a));
    }
}
