//! A client cursor stops drawing once its client loses the pointer or the
//! session locks.
use super::*;
use crate::commit::cursor_surface::CursorPixels;
use crate::commit::cursor_surface::CursorSurfaceStateOps as _;
use crate::cursor_theme::Image;
use wayland_protocols::ext::session_lock::v1::client::ext_session_lock_manager_v1::ExtSessionLockManagerV1 as Manager;
use wm_input::cursor::Source;

fn pixels() -> CursorPixels {
    CursorPixels::test(Image {
        width: 1,
        height: 1,
        hotspot: (0, 0),
        pixels: vec![0xffff_ffff],
    })
}

/// The client asked for an empty cursor surface while under the pointer.
fn request_empty_cursor(fixture: &mut Fixture, index: usize) -> usize {
    let id = fixture.add_surface(index);
    let state = &mut fixture.harness.state;
    let slot = state.surfaces.iter().position(|s| s.id == id).unwrap();
    state.pointer.cursor.source = Some(Source {
        surface: Some(state.surfaces[slot].obj.clone()),
        hotspot: (0, 0),
    });
    slot
}

#[stilra_unit::test]
fn cursor_surface_committed_after_lock_is_not_drawn() {
    let mut fixture = Fixture::new();
    let slot = request_empty_cursor(&mut fixture, 0);
    let peer = fixture.peer(0);
    let _lock = peer
        .bind_default::<Manager>()
        .lock(&peer.queue.handle(), ());
    fixture.pump();
    assert!(fixture.harness.state.session.lock.locked());
    let state = &mut fixture.harness.state;
    assert!(state.pointer.cursor.source.is_none());
    state.surfaces[slot].image.cursor_pixels = Some(pixels());
    state.apply_client_cursor();
    assert!(!state.pointer.cursor.is_client());
}

#[stilra_unit::test]
fn cursor_surface_of_a_client_without_pointer_focus_is_not_drawn() {
    let mut fixture = Fixture::new();
    let other = fixture.add_peer();
    fixture.focus(other);
    let slot = request_empty_cursor(&mut fixture, 0);
    let state = &mut fixture.harness.state;
    state.surfaces[slot].image.cursor_pixels = Some(pixels());
    state.apply_client_cursor();
    assert!(!state.pointer.cursor.is_client());
}
