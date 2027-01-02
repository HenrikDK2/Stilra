//! Regression tests for C1 (drag/DnD lock isolation) and C2 (Wayland clipboard & primary selection lock isolation).

use wm_gpu_frame::direct::DirectState;
use wm_lifecycle::cleanup::LifecycleCleanupState as _;
use wm_lifecycle::pass::PassState as _;
use wm_links::contracts::SessionLockPresentedState as _;
use wm_window_ops::arrange::ArrangeState as _;
pub(crate) mod clipboard;
pub(crate) mod drag;

use std::collections::BTreeMap;
use stilra_journey::testing::PassHarness;
use stilra_wlclient::noop_core;
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{
        wl_compositor::WlCompositor,
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::WlDataDeviceManager,
        wl_data_offer::WlDataOffer,
        wl_data_source::{self, WlDataSource},
        wl_output::WlOutput,
        wl_pointer::{self, WlPointer},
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
use wm_state::State;

#[derive(Default)]
struct Probe {
    globals: BTreeMap<String, u32>,
    pointer_enters: usize,
    pointer_serial: u32,
    source_cancelled: usize,
    source_dropped: usize,
    source_sends: usize,
    primary_cancelled: usize,
    primary_sends: usize,
    clip_events: Vec<bool>,
    clip_offer: Option<WlDataOffer>,
    primary_events: Vec<bool>,
    primary_offer: Option<PrimaryOffer>,
}

stilra_journey::testing::peer::record_globals!(Probe);

noop_core!(
    Probe: WlCompositor, WlSurface, WlSeat, WlOutput,
    WlDataDeviceManager, WlDataOffer, PrimaryManager, PrimaryOffer,
    LockManager, Lock, LockSurface
);

impl Dispatch<WlPointer, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter { .. } => state.pointer_enters += 1,
            wl_pointer::Event::Button { serial, .. } => state.pointer_serial = serial,
            _ => {}
        }
    }
}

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
        match event {
            primary_source::Event::Send { .. } => state.primary_sends += 1,
            primary_source::Event::Cancelled => state.primary_cancelled += 1,
            _ => {}
        }
    }
}

struct Rig {
    display: Display<State>,
    state: State,
    peers: [Option<stilra_journey::testing::peer::Peer<Probe>>; 2],
}

impl Rig {
    fn new() -> Self {
        let (harness, first) = PassHarness::new(false);
        let (display, state) = harness.into_parts();
        let second = stilra_journey::testing::peer::connect(&display, &state.consent.policy);
        let mut rig = Self {
            display,
            state,
            peers: [first, second]
                .map(|stream| Some(stilra_journey::testing::peer::Peer::new(stream))),
        };
        rig.pump();
        rig
    }

    fn peer(&self, index: usize) -> &stilra_journey::testing::peer::Peer<Probe> {
        self.peers[index].as_ref().unwrap()
    }

    fn peer_mut(&mut self, index: usize) -> &mut stilra_journey::testing::peer::Peer<Probe> {
        self.peers[index].as_mut().unwrap()
    }

    fn pump(&mut self) {
        stilra_journey::testing::peer::pump(&mut self.peers, || {
            self.display.dispatch_clients(&mut self.state).unwrap();
            self.state.cleanup();
            self.state.flush_client_events(&mut self.display).unwrap();
        });
    }

    fn lock_only(&mut self, locker: usize) -> Lock {
        let client = self.peer(locker);
        let q = &client.queue.handle();
        let lock = client.bind::<LockManager>(1).lock(q, ());
        self.pump();
        self.state.prepare_present();
        self.state.clock.seq += 1;
        let seq = self.state.clock.seq;
        self.state.lock_frame_shown(seq);
        self.pump();
        lock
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
        self.state.clock.seq += 1;
        let seq = self.state.clock.seq;
        self.state.lock_frame_shown(seq);
        self.pump();
        (lock, role, id)
    }
}
