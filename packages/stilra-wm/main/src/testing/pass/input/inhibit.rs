//! A client's shortcut inhibitor takes the compositor shortcuts, except the capture kill
//! switches and the lock: an app must not keep the user from stopping a capture.
use super::*;
use crate::handlers::input_lock::SeatInputLockState as _;

const SUPER: u32 = 125;
const P: u32 = 25;
const TWO: u32 = 3;

fn chord(fixture: &mut Fixture, modifiers: &[u32], key: u32) {
    for &modifier in modifiers {
        fixture.key(modifier, true);
    }

    fixture.key(key, true);
    fixture.key(key, false);

    for &modifier in modifiers.iter().rev() {
        fixture.key(modifier, false);
    }
}

fn inhibited() -> Fixture {
    let mut fixture = Fixture::new();
    let peer = fixture.peer(0);
    let surface = peer.probe.surface.clone().unwrap();
    peer.bind_default::<InhibitManager>().inhibit_shortcuts(
        &surface,
        &peer.bind_default::<WlSeat>(),
        &peer.queue.handle(),
        (),
    );
    fixture.pump();
    assert!(
        fixture.harness.state.shortcuts_inhibited(),
        "the focused surface's inhibitor is active"
    );
    fixture
}

#[stilra_unit::test]
fn private_mode_still_toggles_under_an_inhibitor() {
    let mut fixture = inhibited();
    assert!(!fixture.harness.state.capture.private);
    chord(&mut fixture, &[SUPER, SHIFT], P);
    assert!(fixture.harness.state.capture.private);
    chord(&mut fixture, &[SUPER, SHIFT], P);
    assert!(!fixture.harness.state.capture.private);
}

#[stilra_unit::test]
fn other_shortcuts_stay_inhibited() {
    let mut fixture = inhibited();
    let before = fixture.harness.state.model.active_workspace();
    chord(&mut fixture, &[SUPER], TWO);
    assert_eq!(fixture.harness.state.model.active_workspace(), before);
    assert_eq!(fixture.keys(0).len(), 4, "the keys reached the client");
}

#[stilra_unit::test]
fn shortcuts_without_an_inhibitor_still_run() {
    let mut fixture = Fixture::new();
    chord(&mut fixture, &[SUPER], TWO);
    assert_ne!(fixture.harness.state.model.active_workspace(), 0);
}

#[stilra_unit::test]
fn exclusive_overlay_inhibits_shortcuts_and_blocks_xwayland_forwarding() {
    use std::os::unix::net::UnixStream;
    use std::sync::Arc;
    use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::KeyboardInteractivity;

    const BTN_SIDE: u32 = 275;
    const PRE_KEY: u32 = 30;
    const SECRET_KEY: u32 = 31;

    let mut fixture = Fixture::new();
    fixture.harness.state.x.keys = crate::xwayland::Keys::All;

    // Connect a peer tagged with xwayland::Peer so pass_xkey/pass_xbutton target it.
    let (server, client) = UnixStream::pair().unwrap();
    fixture
        .harness
        .display
        .handle()
        .insert_client(server, Arc::new(crate::xwayland::Peer))
        .unwrap();
    let x_idx = fixture.clients.len();
    fixture.clients.push(Some(fixture::Peer::new(client)));
    fixture.pump();
    {
        let xpeer = fixture.peer(x_idx);
        xpeer.probe.background_keys = true;
        let q = &xpeer.queue.handle();
        let seat = xpeer.bind_default::<WlSeat>();
        seat.get_keyboard(q, ());
        seat.get_pointer(q, ());
    }
    fixture.pump();

    // Baseline without exclusive overlay: keys and non-primary buttons forward to Xwayland.
    assert!(!fixture.harness.state.shortcuts_inhibited());
    fixture.key(PRE_KEY, true);
    fixture.button(BTN_SIDE, true);
    fixture.button(BTN_SIDE, false);
    assert_eq!(fixture.keys(x_idx), [(PRE_KEY, true)]);
    assert_eq!(
        std::mem::take(&mut fixture.peer(x_idx).probe.buttons),
        [(BTN_SIDE, true), (BTN_SIDE, false)]
    );

    // Map an exclusive Layer::Overlay surface (e.g. Polkit authentication prompt).
    let peer = fixture.peer(0);
    let q = &peer.queue.handle();
    let layer_shell = peer.bind_default::<LayerShell>();
    let overlay_wl = peer.bind_default::<WlCompositor>().create_surface(q, ());
    let _layer_surface = layer_shell.get_layer_surface(
        &overlay_wl,
        None,
        wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::Layer::Overlay,
        "polkit".into(),
        q,
        (),
    );
    _layer_surface.set_keyboard_interactivity(
        wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::KeyboardInteractivity::Exclusive,
    );
    overlay_wl.commit();
    fixture.pump();
    let layer_surf = fixture
        .harness
        .state
        .surfaces
        .iter_mut()
        .find(|s| s.layer_shell.namespace == "polkit")
        .unwrap();
    layer_surf.mapped = true;
    layer_surf.layer_shell.layout.stack = 2;
    layer_surf.layer_shell.layout.keyboard = KeyboardInteractivity::Exclusive;
    fixture.harness.state.arrange();
    fixture.pump();

    assert!(fixture.harness.state.shortcuts_inhibited());

    // Normal compositor shortcuts are inhibited, while capture kill switches still survive.
    let ws_before = fixture.harness.state.model.active_workspace();
    chord(&mut fixture, &[SUPER], TWO);
    assert_eq!(fixture.harness.state.model.active_workspace(), ws_before);
    chord(&mut fixture, &[SUPER, SHIFT], P);
    assert!(fixture.harness.state.capture.private);

    // Pre-inhibit held key releases cleanly in Xwayland (no stuck key),
    // while keys and non-primary buttons pressed during the overlay never leak to Xwayland.
    fixture.key(PRE_KEY, false);
    fixture.key(SECRET_KEY, true);
    fixture.key(SECRET_KEY, false);
    fixture.button(BTN_SIDE, true);
    fixture.button(BTN_SIDE, false);
    assert_eq!(fixture.keys(x_idx), [(PRE_KEY, false)]);
    assert!(fixture.peer(x_idx).probe.buttons.is_empty());

    // Unmapping the exclusive overlay restores normal shortcut & X11 forwarding behavior.
    let layer_surf = fixture
        .harness
        .state
        .surfaces
        .iter_mut()
        .find(|s| s.layer_shell.namespace == "polkit")
        .unwrap();
    layer_surf.mapped = false;
    fixture.harness.state.arrange();
    fixture.pump();
    assert!(!fixture.harness.state.shortcuts_inhibited());

    fixture.key(SECRET_KEY, true);
    fixture.key(SECRET_KEY, false);
    assert_eq!(
        fixture.keys(x_idx),
        [(SECRET_KEY, true), (SECRET_KEY, false)]
    );
}
