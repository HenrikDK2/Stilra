//! Regression tests for C1 (drag/DnD lock isolation) and C2 (Wayland clipboard & primary selection lock isolation).

mod clipboard;

use crate::{
    State,
    handlers::dnd_grab::Grab,
    testing::{PassHarness, peer},
};
use std::collections::BTreeMap;
use stilra_wlclient::noop_core;
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{
        wl_compositor::WlCompositor,
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::{DndAction, WlDataDeviceManager},
        wl_data_offer::WlDataOffer,
        wl_data_source::{self, WlDataSource},
        wl_output::WlOutput,
        wl_pointer::WlPointer,
        wl_seat::WlSeat,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::{
    ext::session_lock::v1::client::{
        ext_session_lock_manager_v1::ExtSessionLockManagerV1 as LockManager,
        ext_session_lock_surface_v1::ExtSessionLockSurfaceV1 as LockSurface,
        ext_session_lock_v1::ExtSessionLockV1 as Lock,
    },
    wp::primary_selection::zv1::client::{
        zwp_primary_selection_device_manager_v1::ZwpPrimarySelectionDeviceManagerV1 as PrimaryManager,
        zwp_primary_selection_device_v1::{
            self as primary_device, ZwpPrimarySelectionDeviceV1 as PrimaryDevice,
        },
        zwp_primary_selection_offer_v1::ZwpPrimarySelectionOfferV1 as PrimaryOffer,
        zwp_primary_selection_source_v1::{
            self as primary_source, ZwpPrimarySelectionSourceV1 as PrimarySource,
        },
    },
};
use wayland_server::Display;
use wm_core::layout::Rect;

#[derive(Default)]
struct Probe {
    globals: BTreeMap<String, u32>,
    source_cancelled: usize,
    source_dropped: usize,
    source_sends: usize,
    primary_sends: usize,
    clip_events: Vec<bool>,
    clip_offer: Option<WlDataOffer>,
    primary_events: Vec<bool>,
    primary_offer: Option<PrimaryOffer>,
}

crate::testing::peer::record_globals!(Probe);

noop_core!(
    Probe: WlCompositor, WlSurface, WlSeat, WlOutput, WlPointer,
    WlDataDeviceManager, WlDataOffer, PrimaryManager, PrimaryOffer,
    LockManager, Lock, LockSurface
);

impl Dispatch<WlDataSource, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &WlDataSource,
        event: wl_data_source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_source::Event::Cancelled => state.source_cancelled += 1,
            wl_data_source::Event::DndDropPerformed => state.source_dropped += 1,
            wl_data_source::Event::Send { .. } => state.source_sends += 1,
            _ => {}
        }
    }
}

impl Dispatch<WlDataDevice, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_device::Event::Selection { id } = event {
            state.clip_events.push(id.is_some());
            state.clip_offer = id;
        }
    }

    wayland_client::event_created_child!(Probe, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ()),
    ]);
}

impl Dispatch<PrimaryDevice, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &PrimaryDevice,
        event: primary_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let primary_device::Event::Selection { id } = event {
            state.primary_events.push(id.is_some());
            state.primary_offer = id;
        }
    }

    wayland_client::event_created_child!(Probe, PrimaryDevice, [
        primary_device::EVT_DATA_OFFER_OPCODE => (PrimaryOffer, ()),
    ]);
}

impl Dispatch<PrimarySource, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &PrimarySource,
        event: primary_source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let primary_source::Event::Send { .. } = event {
            state.primary_sends += 1;
        }
    }
}

struct Rig {
    display: Display<State>,
    state: State,
    peers: [Option<peer::Peer<Probe>>; 2],
}

impl Rig {
    fn new() -> Self {
        let (harness, first) = PassHarness::new(false);
        let (display, state) = harness.into_parts();
        let second = peer::connect(&display, &state.policy);
        let mut rig = Self {
            display,
            state,
            peers: [first, second].map(|stream| Some(peer::Peer::new(stream))),
        };
        rig.pump();
        rig
    }

    fn peer(&self, index: usize) -> &peer::Peer<Probe> {
        self.peers[index].as_ref().unwrap()
    }

    fn pump(&mut self) {
        peer::pump(&mut self.peers, || {
            self.display.dispatch_clients(&mut self.state).unwrap();
            self.state.cleanup();
            self.state.flush_client_events(&mut self.display).unwrap();
        });
    }

    fn lock_with_surface(&mut self, locker: usize) -> (Lock, LockSurface, u32) {
        let client = self.peer(locker);
        let q = &client.queue.handle();
        let lock = client.bind::<LockManager>(1).lock(q, ());
        let surface = client.bind::<WlCompositor>(1).create_surface(q, ());
        let output = client.bind::<WlOutput>(1);
        let role = lock.get_lock_surface(&surface, &output, q, ());
        self.pump();
        let lock_surf = self.state.surfaces.last_mut().unwrap();
        lock_surf.mapped = true;
        let id = lock_surf.id;
        self.state.arrange();
        self.state.prepare_present();
        self.state.seq += 1;
        let seq = self.state.seq;
        self.state.lock_frame_shown(seq);
        self.pump();
        (lock, role, id)
    }
}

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
    rig.state.surfaces[icon_idx].image_w = 24;
    rig.state.surfaces[icon_idx].image_h = 24;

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

    assert!(rig.state.drag_drop.is_some());
    assert!(rig.state.surfaces[icon_idx].drag_icon);
    assert_eq!(rig.state.surfaces[icon_idx].stack, 3);
    assert!(rig.state.surfaces[icon_idx].rect.is_some());

    // Direct cancel_touches() must cancel an active touch drag_drop without dropping.
    rig.state.cancel_touches();
    rig.pump();
    assert!(rig.state.drag_drop.is_none());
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
    assert!(rig.state.drag_drop.is_some());
    assert!(rig.state.surfaces[icon_idx].rect.is_some());

    let (_lock, _role, _lock_id) = rig.lock_with_surface(1);
    assert!(rig.state.session_lock.locked());
    assert!(rig.state.drag_drop.is_none());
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
    rig.state.surfaces[icon_idx].pending_drag_offset = Some((4, 4));
    rig.state.commit_drag_icon(icon_idx);
    assert!(rig.state.surfaces[icon_idx].rect.is_none());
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
    assert_eq!(rig.state.hover.over.as_ref(), Some(&lock_obj));

    // Defense-in-depth: start_interactive is refused while locked.
    rig.state.start_interactive(win_id, 272, false, true);
    assert!(rig.state.drag.is_none());
}
