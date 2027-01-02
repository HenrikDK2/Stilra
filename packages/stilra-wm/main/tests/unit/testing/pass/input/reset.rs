use super::*;
use stilra_wlclient::noop_core;
use wayland_protocols::ext::session_lock::v1::client::{
    ext_session_lock_manager_v1::ExtSessionLockManagerV1 as Manager,
    ext_session_lock_v1::ExtSessionLockV1 as Lock,
};

noop_core!(Probe: Manager, Lock);

#[stilra_unit::test]
fn focus_leave_and_reset_cannot_donate_a_release_to_new_focus() {
    let mut fixture = Fixture::new();
    fixture.key(KEY, true);
    let other = fixture.add_peer();
    fixture.focus(other);
    fixture.harness.state.reset_input();
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, true)]);
    assert!(fixture.keys(other).is_empty());
    fixture.key(KEY, false);
    assert!(fixture.keys(other).is_empty());
    fixture.key(KEY, true);
    fixture.key(KEY, false);
    assert_eq!(fixture.keys(other), [(KEY, true), (KEY, false)]);
}

#[stilra_unit::test]
fn reset_closes_the_press_at_the_still_focused_keyboard() {
    let mut fixture = Fixture::new();
    fixture.key(KEY, true);
    fixture.harness.state.reset_input();
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, true), (KEY, false)]);
    fixture.key(KEY, false);
    assert!(fixture.keys(0).is_empty());
}

#[stilra_unit::test]
fn reset_retires_virtual_owners_before_the_next_press() {
    let mut fixture = Fixture::new();
    let keyboard = fixture.keyboard(0);
    keyboard.key(1, KEY, 1);
    fixture.pump();
    fixture.harness.state.reset_input();
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, true), (KEY, false)]);
    keyboard.key(2, KEY, 0);
    keyboard.key(3, KEY, 1);
    keyboard.key(4, KEY, 0);
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, true), (KEY, false)]);
}

#[stilra_unit::test]
fn reset_restores_virtual_keymap_and_modifiers_but_keeps_lock_toggles() {
    use std::{
        io::Write,
        os::{fd::AsFd, unix::fs::FileExt},
    };
    let mut fixture = Fixture::new();
    let original_size = fixture.harness.state.seat.keymap_size;
    let mut original = vec![0; original_size as usize];
    fixture
        .harness
        .state
        .seat
        .keymap
        .read_exact_at(&mut original, 0)
        .unwrap();
    let mut changed = original[..original.len() - 1].to_vec();
    changed.extend_from_slice(b"\n// reset override\n\0");
    let mut keymap = stilra_sys::memory::anonymous_file().unwrap();
    keymap.write_all(&changed).unwrap();
    stilra_sys::memory::seal(&keymap).unwrap();
    let keyboard = fixture.keyboard(0);
    keyboard.keymap(1, keymap.as_fd(), changed.len() as u32);
    keyboard.modifiers(1, 0, 2, 0);
    keyboard.key(1, KEY, 1);
    fixture.pump();
    assert_eq!(fixture.peer(0).probe.keymap_size, changed.len() as u32);
    fixture.harness.state.reset_input();
    fixture.pump();
    assert_eq!(fixture.peer(0).probe.keymap_size, original_size);
    assert_eq!(fixture.harness.state.seat.mods[..3], [0, 0, 2]);
    assert_eq!(fixture.keys(0), [(KEY, true), (KEY, false)]);
    keyboard.key(2, KEY, 1);
    keyboard.key(3, KEY, 0);
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, true), (KEY, false)]);
}

#[stilra_unit::test]
fn lock_focus_cannot_receive_an_old_key_release_during_reset() {
    let mut fixture = Fixture::new();
    fixture.key(KEY, true);
    let peer = fixture.peer(0);
    let _lock = peer
        .bind_default::<Manager>()
        .lock(&peer.queue.handle(), ());
    fixture.pump();
    assert!(fixture.harness.state.session.lock.locked());
    fixture.harness.state.reset_input();
    fixture.pump();
    assert_eq!(fixture.keys(0), [(KEY, true)]);
}
