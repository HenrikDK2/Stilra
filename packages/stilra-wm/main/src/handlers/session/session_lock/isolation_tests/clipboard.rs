//! Regression tests for C2 (Wayland clipboard & primary selection lock isolation).

use super::{PrimaryManager, Rig};
use std::os::{fd::AsFd, unix::net::UnixStream};
use wayland_client::protocol::{
    wl_compositor::WlCompositor, wl_data_device_manager::WlDataDeviceManager, wl_seat::WlSeat,
};

#[stilra_unit::test]
fn locked_session_hides_wayland_clipboard_and_primary_selection_and_restores_on_unlock() {
    let mut rig = Rig::new();
    let app = rig.peer(0);
    let aq = &app.queue.handle();
    let _app_surf = app.bind::<WlCompositor>(1).create_surface(aq, ());
    let app_seat = app.bind::<WlSeat>(5);
    let _app_clip = app
        .bind::<WlDataDeviceManager>(3)
        .get_data_device(&app_seat, aq, ());
    let app_primary_mgr = app.bind::<PrimaryManager>(1);
    let app_primary_dev = app_primary_mgr.get_device(&app_seat, aq, ());
    let app_primary_source = app_primary_mgr.create_source(aq, ());
    app_primary_source.offer("text/plain".to_owned());
    rig.pump();

    let app_id = rig.state.surfaces[0].id;
    rig.state.surfaces[0].mapped = true;
    rig.state.model.insert_with_geometry(app_id, None, None);
    rig.state.arrange();
    rig.state
        .set_x_text(Some(b"secret-password".as_slice().into()));
    app_primary_dev.set_selection(Some(&app_primary_source), 1);
    rig.pump();

    let pre_lock_clip = rig
        .peer(0)
        .probe
        .clip_offer
        .clone()
        .expect("pre-lock clipboard offer");
    let pre_lock_primary = rig
        .peer(0)
        .probe
        .primary_offer
        .clone()
        .expect("pre-lock primary offer");

    // Lock the session and give keyboard focus to the lock surface.
    let (lock, _role, lock_id) = rig.lock_with_surface(1);
    let lock_obj = rig
        .state
        .surfaces
        .iter()
        .find(|s| s.id == lock_id)
        .unwrap()
        .obj
        .clone();
    assert_eq!(rig.state.focused.as_ref(), Some(&lock_obj));

    // Lock client binding clipboard & primary devices while focused must only see None.
    let locker = rig.peer(1);
    let lq = &locker.queue.handle();
    let lock_seat = locker.bind::<WlSeat>(5);
    let lock_clip_mgr = locker.bind::<WlDataDeviceManager>(3);
    let lock_clip_dev = lock_clip_mgr.get_data_device(&lock_seat, lq, ());
    let lock_primary_mgr = locker.bind::<PrimaryManager>(1);
    let lock_primary_dev = lock_primary_mgr.get_device(&lock_seat, lq, ());
    rig.pump();

    assert_eq!(rig.peer(1).probe.clip_events, [false]);
    assert!(rig.peer(1).probe.clip_offer.is_none());
    assert_eq!(rig.peer(1).probe.primary_events, [false]);
    assert!(rig.peer(1).probe.primary_offer.is_none());
    // Previously focused unlocked client was also cleared to None on lock.
    assert_eq!(rig.peer(0).probe.clip_events.last(), Some(&false));
    assert_eq!(rig.peer(0).probe.primary_events.last(), Some(&false));

    // SetSelection while locked must be ignored for both clipboard and primary selection.
    let lock_clip_source = lock_clip_mgr.create_data_source(lq, ());
    lock_clip_source.offer("text/plain".to_owned());
    lock_clip_dev.set_selection(Some(&lock_clip_source), 2);
    let lock_primary_source = lock_primary_mgr.create_source(lq, ());
    lock_primary_source.offer("text/plain".to_owned());
    lock_primary_dev.set_selection(Some(&lock_primary_source), 2);
    // Receive on pre-lock offers while locked must produce zero writes / sends.
    let (clip_write, _clip_read) = UnixStream::pair().unwrap();
    pre_lock_clip.receive("text/plain".to_owned(), clip_write.as_fd());
    let (primary_write, _primary_read) = UnixStream::pair().unwrap();
    pre_lock_primary.receive("text/plain".to_owned(), primary_write.as_fd());
    rig.pump();

    assert!(rig.state.clipboard.writes.is_empty());
    assert_eq!(rig.peer(0).probe.primary_sends, 0);
    assert_eq!(
        rig.state.clipboard.x_text.as_deref(),
        Some(b"secret-password".as_slice())
    );

    // Unlock restores clipboard and primary selection offers to the refocused app.
    lock.unlock_and_destroy();
    rig.pump();
    assert!(!rig.state.session_lock.locked());
    assert_eq!(rig.peer(0).probe.clip_events.last(), Some(&true));
    assert_eq!(rig.peer(0).probe.primary_events.last(), Some(&true));

    let post_unlock_clip = rig
        .peer(0)
        .probe
        .clip_offer
        .clone()
        .expect("re-offered clipboard after unlock");
    let (restored_write, _restored_read) = UnixStream::pair().unwrap();
    post_unlock_clip.receive("text/plain".to_owned(), restored_write.as_fd());
    rig.pump();
    assert_eq!(rig.state.clipboard.writes.len(), 1);
    assert_eq!(rig.state.clipboard.writes[0].1.as_ref(), b"secret-password");
}
