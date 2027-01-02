//! Regression tests for C1 (touch/pointer DnD, drag icon, and window drag lock isolation).

use super::Rig;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_data_device_manager::{DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_server::protocol::wl_pointer::ButtonState;
use wm::testing::internals::handlers::selection::dnd_grab::DndGrabState as _;
use wm::testing::internals::input::input_devices::touch::TouchState as _;
use wm::testing::internals::input::ownership::OwnershipStateApi as _;
use wm::testing::internals::input::pointer::motion::PointerMotionState as _;
use wm_core::layout::Rect;
use wm_focus::drag_icon::DragIconState as _;
use wm_focus::hit::PointerHitState as _;
use wm_seat_model::grab::Grab;
use wm_window_ops::arrange::ArrangeState as _;
use wm_window_ops::drag::DragState as _;

#[stilra_unit::test]
fn lock_cancels_touch_dnd_hides_drag_icon_and_blocks_live_commits_and_drops() {
    let mut rig = Rig::new();
    let app = rig.peer(0);
    let q = &app.queue.handle();
    let comp = app.bind::<WlCompositor>(1);
    let origin = comp.create_surface(q, ());
    let icon = comp.create_surface(q, ());
    let seat = app.bind::<WlSeat>(5);
    let mgr = app.bind::<WlDataDeviceManager>(3);
    let device = mgr.get_data_device(&seat, q, ());
    let source = mgr.create_data_source(q, ());
    source.offer("text/plain".to_owned());
    source.set_actions(DndAction::Copy);
    rig.pump();

    let origin_idx = rig.state.surfaces.len() - 2;
    let icon_idx = rig.state.surfaces.len() - 1;
    let origin_srv = rig.state.surfaces[origin_idx].obj.clone();
    rig.state.surfaces[origin_idx].mapped = true;
    rig.state.surfaces[origin_idx].rect = Some(Rect::new(0, 0, 400, 400));
    rig.state.surfaces[icon_idx].mapped = true;
    rig.state.surfaces[icon_idx].image.w = 24;
    rig.state.surfaces[icon_idx].image.h = 24;

    rig.state.serial = rig.state.serial.wrapping_add(1);
    let serial = rig.state.serial;
    rig.state.record_grab(
        origin_srv,
        Grab::Touch {
            device: 0,
            slot: 0,
            point: (50.0, 50.0),
        },
    );
    device.start_drag(Some(&source), &origin, Some(&icon), serial);
    rig.pump();

    assert!(rig.state.selection.drag_drop.is_some());
    assert!(rig.state.surfaces[icon_idx].drag.role);
    assert_eq!(rig.state.surfaces[icon_idx].order.layer, 3);
    assert!(rig.state.surfaces[icon_idx].rect.is_some());

    // Direct cancel_touches() must cancel an active touch drag_drop without dropping.
    rig.state.cancel_touches();
    rig.pump();
    assert!(rig.state.selection.drag_drop.is_none());
    assert!(rig.state.surfaces[icon_idx].rect.is_none());
    assert_eq!(rig.peer(0).probe.source_cancelled, 1);
    assert_eq!(rig.peer(0).probe.source_dropped, 0);

    // Start a fresh touch drag and lock the session while it is active.
    let source2 = rig
        .peer(0)
        .bind::<WlDataDeviceManager>(3)
        .create_data_source(&rig.peer(0).queue.handle(), ());
    source2.offer("text/plain".to_owned());
    source2.set_actions(DndAction::Copy);
    rig.pump();
    let origin_srv = rig.state.surfaces[origin_idx].obj.clone();
    rig.state.serial = rig.state.serial.wrapping_add(1);
    let serial2 = rig.state.serial;
    rig.state.record_grab(
        origin_srv,
        Grab::Touch {
            device: 0,
            slot: 1,
            point: (60.0, 60.0),
        },
    );
    device.start_drag(Some(&source2), &origin, Some(&icon), serial2);
    rig.pump();
    assert!(rig.state.selection.drag_drop.is_some());
    assert!(rig.state.surfaces[icon_idx].rect.is_some());

    let (_lock, _role, _lock_id) = rig.lock_with_surface(1);
    assert!(rig.state.session.lock.locked());
    assert!(rig.state.selection.drag_drop.is_none());
    assert!(rig.state.seat.handlers.grab_press.is_none());
    assert!(rig.state.surfaces[icon_idx].rect.is_none());
    assert_eq!(rig.peer(0).probe.source_cancelled, 2);
    assert_eq!(rig.peer(0).probe.source_dropped, 0);

    // Defense-in-depth: arrange_windows and commit_drag_icon must never reveal drag_icon while locked.
    let stale = Rect::new(10, 10, 24, 24);
    rig.state.surfaces[icon_idx].rect = Some(stale);
    rig.state.dirty.clear();
    rig.state.arrange();
    assert!(rig.state.surfaces[icon_idx].rect.is_none());
    assert!(rig.state.dirty.iter().any(|r| r == stale));

    rig.state.surfaces[icon_idx].rect = Some(stale);
    rig.state.surfaces[icon_idx].drag.pending_offset = Some((4, 4));
    rig.state.commit_drag_icon(icon_idx);
    assert!(rig.state.surfaces[icon_idx].rect.is_none());
}

#[stilra_unit::test]
fn lock_cancels_pointer_dnd_without_spurious_desktop_pointer_enter() {
    let mut rig = Rig::new();
    let app = rig.peer(0);
    let q = &app.queue.handle();
    let origin = app.bind::<WlCompositor>(1).create_surface(q, ());
    let seat = app.bind::<WlSeat>(5);
    let _pointer = seat.get_pointer(q, ());
    let mgr = app.bind::<WlDataDeviceManager>(3);
    let device = mgr.get_data_device(&seat, q, ());
    let source = mgr.create_data_source(q, ());
    source.offer("text/plain".to_owned());
    source.set_actions(DndAction::Copy);
    rig.pump();

    let win_id = rig.state.surfaces[0].id;
    rig.state.surfaces[0].mapped = true;
    rig.state.model.insert_with_geometry(win_id, None, None);
    rig.state.arrange();

    rig.state.motion(1, 100.0, 100.0);
    rig.pump();
    rig.state.pointer_button(2, 272, ButtonState::Pressed);
    rig.pump();

    let serial = rig.peer(0).probe.pointer_serial;
    device.start_drag(Some(&source), &origin, None, serial);
    rig.pump();
    assert!(rig.state.selection.drag_drop.is_some());

    let enters_before_lock = rig.peer(0).probe.pointer_enters;
    let _lock = rig.lock_only(1);

    assert!(rig.state.session.lock.locked());
    assert!(rig.state.selection.drag_drop.is_none());
    assert_eq!(rig.peer(0).probe.source_cancelled, 1);
    assert_eq!(rig.peer(0).probe.source_dropped, 0);
    assert_eq!(
        rig.peer(0).probe.pointer_enters,
        enters_before_lock,
        "cancelling pointer DnD on lock must not emit wl_pointer.enter to behind-lock windows"
    );

    // Defense-in-depth: surface_at/input_target skips non-lock surfaces while locked
    // even if a desktop surface still carries a rect.
    rig.state.surfaces[0].rect = Some(Rect::new(0, 0, 400, 400));
    assert!(rig.state.input_target((100.0, 100.0)).is_none());
}

#[stilra_unit::test]
fn lock_cancels_window_drag_and_does_not_swallow_lock_pointer_input() {
    let mut rig = Rig::new();
    let app = rig.peer(0);
    let _win = app
        .bind::<WlCompositor>(1)
        .create_surface(&app.queue.handle(), ());
    let locker = rig.peer(1);
    let _lock_pointer = locker
        .bind::<WlSeat>(5)
        .get_pointer(&locker.queue.handle(), ());
    rig.pump();

    let win_id = rig.state.surfaces[0].id;
    rig.state.surfaces[0].mapped = true;
    rig.state.model.insert_with_geometry(win_id, None, None);
    rig.state.arrange();
    rig.state.start_interactive(win_id, 272, false, true);
    assert!(rig.state.drag.is_some());

    let (_lock, _role, lock_id) = rig.lock_with_surface(1);
    assert!(rig.state.drag.is_none());

    rig.state.motion(10, 100.0, 100.0);
    rig.pump();
    let lock_obj = rig
        .state
        .surfaces
        .iter()
        .find(|s| s.id == lock_id)
        .unwrap()
        .obj
        .clone();
    assert_eq!(rig.state.pointer.hover.over.as_ref(), Some(&lock_obj));

    // Defense-in-depth: start_interactive is refused while locked, and drag_motion
    // cancels any stale drag without swallowing pointer input.
    rig.state.start_interactive(win_id, 272, false, true);
    assert!(rig.state.drag.is_none());

    rig.state.session.lock.set_locked(false);
    rig.state.arrange();
    rig.state.start_interactive(win_id, 272, false, true);
    assert!(rig.state.drag.is_some());
    rig.state.session.lock.set_locked(true);
    assert!(!rig.state.drag_motion(120, 120));
    assert!(rig.state.drag.is_none());
}
