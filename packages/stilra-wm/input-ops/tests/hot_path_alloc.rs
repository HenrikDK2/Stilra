//! Isolated process proving pointer motion and keys reach a client without allocating once warm.

use std::io::Read;
use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_thread_allocations};
use wayland_server::protocol::{wl_keyboard::WlKeyboard, wl_pointer::WlPointer};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource};
use wm_core_api::layout::Rect;
use wm_input_base::input::pointer::coalesce::CoalesceState as _;
use wm_input_ops::keymap::KeymapStateApi as _;
use wm_input_ops::keys::KeyEntryState as _;
use wm_input_ops::pointer::motion::PointerMotionState as _;
use wm_state::State;
use wm_testbed::Scene;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

struct Seat;

macro_rules! ignore_requests {
    ($($interface:ty),*) => {$(
        impl Dispatch<$interface, Seat> for State {
            fn request(
                _: &mut Self,
                _: &Client,
                _: &$interface,
                _: <$interface as Resource>::Request,
                _: &Seat,
                _: &DisplayHandle,
                _: &mut DataInit<'_, Self>,
            ) {
            }
        }
    )*};
}
ignore_requests!(WlPointer, WlKeyboard);

fn counted(work: impl FnOnce()) -> u64 {
    let (before, _) = allocation_totals();
    count_thread_allocations(true);
    work();
    count_thread_allocations(false);
    let (after, _) = allocation_totals();

    after - before
}

#[test]
fn input_delivery_does_not_allocate() {
    let mut scene = Scene::new(1);

    for id in 2..4 {
        let index = scene.surface(0, id);
        let surface = &mut scene.state.surfaces[index];
        surface.mapped = true;
        surface.rect = Some(Rect::new((id as i32 - 2) * 400, 0, 400, 400));
    }

    let handle = scene.display.handle();
    let client = scene.clients[0].0.clone();
    let pointer = client
        .create_resource::<WlPointer, Seat, State>(&handle, 5, Seat)
        .expect("pointer");
    let keyboard = client
        .create_resource::<WlKeyboard, Seat, State>(&handle, 5, Seat)
        .expect("keyboard");
    scene.state.init_keyboard(&keyboard);
    scene.state.seat.pointers.push(pointer);
    scene
        .state
        .seat
        .keyboards
        .push(wm_input::Keyboard::new(keyboard, false));

    scene.state.focused = Some(scene.state.surfaces[0].obj.clone());

    let mut sink = [0; 65536];
    let mut drain = |scene: &mut Scene| {
        scene.display.flush_clients().expect("flush");
        let mut read = 0;
        while let Ok(n @ 1..) = scene.clients[0].1.read(&mut sink) {
            read += n;
        }
        read
    };

    let mut time = 0;
    let mut run = |scene: &mut Scene, label: &str, event: fn(&mut State, u32)| {
        let (mut allocations, mut bytes) = (0, 0);

        for turn in 0..132 {
            time += 1;
            let made = counted(|| event(&mut scene.state, time));
            bytes += drain(scene);

            if turn >= 32 {
                allocations += made;
            }
        }

        // Each event is at least one 8-byte wayland message the client received.
        assert!(
            bytes >= 132 * 8,
            "{label}: {bytes} bytes reached the client"
        );
        assert_eq!(allocations, 0, "{label}");
    };

    run(&mut scene, "motion within a surface", |state, time| {
        state.motion(time, 100.0 + f64::from(time % 7), 100.0);
        state.flush_motion();
    });
    run(&mut scene, "motion across surfaces", |state, time| {
        state.motion(time, if time % 2 == 0 { 100.0 } else { 500.0 }, 100.0);
        state.flush_motion();
    });
    run(&mut scene, "key press and release", |state, time| {
        state.key(time, 30, true);
        state.key(time, 30, false);
    });
}
