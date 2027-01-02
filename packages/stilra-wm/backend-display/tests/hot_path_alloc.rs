//! Isolated process proving the per-refresh KMS callback and presentation paths allocate
//! nothing of their own once warm. Only what needs no DRM device: a `Head` cannot exist
//! without one.
//!
//! The Wayland server library queues destroyed callbacks in a list that it gives up on every
//! dispatch, so delivering them allocates inside that library. A bare delivery of the same
//! callbacks is the baseline.

use std::io::{Read, Write};
use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_thread_allocations};
use stilra_sys_display::drm::FlipEvent;
use wayland_server::protocol::wl_callback::WlCallback;
use wm_backend_display::events::{complete_kms_staging, complete_vblank_callback};
use wm_backend_kms::{timing, vblank::Vblank};
use wm_core_api::layout::Rect;
use wm_state::State;
use wm_testbed::{Scene, SurfaceData};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

const WARM: u32 = 8;
const COUNTED: u32 = 100;

fn flip(page_flip: bool, user_data: u64, sequence: u32) -> FlipEvent {
    FlipEvent {
        page_flip,
        user_data,
        seconds: sequence,
        microseconds: 0,
        sequence,
        crtc: 0,
    }
}

/// Two callbacks per turn, made ahead: creating them is the client's cost.
fn add_callbacks(scene: &mut Scene, index: usize) {
    for id in 0..2 * (WARM + COUNTED) {
        let callback = scene.clients[0]
            .0
            .create_resource::<WlCallback, SurfaceData, State>(
                &scene.display.handle(),
                1,
                SurfaceData,
            )
            .unwrap_or_else(|error| panic!("callback {id}: {error}"));
        scene.state.surfaces[index].frames.callbacks.push(callback);
    }
}

/// Allocations and bytes of `COUNTED` warm turns. Between turns the client reads its events
/// and sends a `wl_display.sync`, so the server dispatches and cleans up as in a live loop.
fn cost(scene: &mut Scene, mut turn: impl FnMut(&mut State)) -> (u64, u64) {
    let mut sink = [0; 4096];
    let (mut allocations, mut bytes) = (0, 0);

    for number in 0..WARM + COUNTED {
        let before = allocation_totals();
        count_thread_allocations(true);
        turn(&mut scene.state);
        count_thread_allocations(false);
        let after = allocation_totals();

        if number >= WARM {
            allocations += after.0 - before.0;
            bytes += after.1 - before.1;
        }

        // Object 1, opcode 0 in a 12-byte message, new object 2.
        let sync: Vec<u8> = [1_u32, 12 << 16, 2]
            .into_iter()
            .flat_map(u32::to_ne_bytes)
            .collect();
        scene.clients[0].1.write_all(&sync).expect("sync");
        scene
            .display
            .dispatch_clients(&mut scene.state)
            .expect("dispatch");
        scene.display.flush_clients().expect("flush");
        while matches!(scene.clients[0].1.read(&mut sink), Ok(1..)) {}
    }

    (allocations, bytes)
}

#[test]
fn warm_refresh_callbacks_do_not_allocate() {
    let mut scene = Scene::new(1);
    let index = scene.surface(0, 2);
    let surface = &mut scene.state.surfaces[index];
    surface.mapped = true;
    surface.rect = Some(Rect::new(0, 0, 400, 300));
    (surface.image.w, surface.image.h) = (400, 300);

    add_callbacks(&mut scene, index);

    let mut vblank = Vblank::default();
    let mut clock = timing::Timing::new(120_000);
    let mut sequence = 0;
    let refresh = |state: &mut State| {
        // A refresh without a flip, then one with.
        state.surfaces[index].frames.committed = 1;
        let cookie = vblank.request(|_| Ok(())).ok().flatten().expect("cookie");
        vblank.track(cookie, state, None);
        sequence += 1;
        let event = flip(false, cookie, sequence);
        assert!(complete_vblank_callback(
            &mut vblank,
            &mut clock,
            &event,
            state
        ));

        state.surfaces[index].frames.committed = 1;
        sequence += 1;
        timing::submit(state, None);
        timing::complete(
            state,
            &flip(true, u64::from(sequence), sequence),
            120_000,
            false,
        );
        complete_kms_staging(state, false);
    };

    let refreshed = cost(&mut scene, refresh);

    let mut control = Scene::new(1);
    let other = control.surface(0, 2);
    add_callbacks(&mut control, other);

    let bare = cost(&mut control, |state| {
        for callback in state.surfaces[other].frames.callbacks.drain(..2) {
            callback.done(0);
        }
    });

    let left = scene.state.surfaces[index].frames.callbacks.len();
    assert_eq!(left, 0, "every refresh delivered its callbacks");
    assert!(bare.0 > 0, "the baseline delivered one turn at a time");
    assert_eq!(
        refreshed, bare,
        "(allocations, bytes) over {COUNTED} refreshes"
    );
}
