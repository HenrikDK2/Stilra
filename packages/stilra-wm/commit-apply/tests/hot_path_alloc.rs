//! Isolated process proving a warm CPU shm commit that changes one row allocates nothing.

use std::os::unix::fs::FileExt;

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_thread_allocations};
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
use wm_buffer::{shm::Buffer, staged::Update};
use wm_commit_apply::{CommitHooks, apply::apply_commit};
use wm_core_api::layout::Rect;
use wm_state::State;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

struct NoHooks;

impl CommitHooks for NoHooks {
    fn unmap_surface(_: &mut State, _: usize) -> bool {
        false
    }
    fn arrange_after_hint(_: &mut State) {}
    fn arrange_after_commit(_: &mut State, _: Option<bool>) {}
    fn layer_pointer_mapped(_: &mut State, _: bool) {}
}

const SIZE: i32 = 512;

#[test]
fn warm_changed_row_commits_do_not_allocate() {
    let mut scene = wm_testbed::Scene::new(1);
    scene.surface(0, 2);
    let index = scene.surface(0, 3);
    let wm_testbed::Scene {
        mut display,
        mut state,
        mut clients,
    } = scene;
    let mut peer = clients.remove(0).1;
    // A surface without a role is read as a cursor candidate.
    state.surfaces[index].drag.role = true;
    let client = state.surfaces[index].obj.client().unwrap();
    let raw = Buffer::test_shm(&client, SIZE, SIZE);
    let file = raw.file.clone();
    let buffer = client
        .create_resource::<WlBuffer, _, State>(&display.handle(), 1, raw)
        .unwrap();

    let row = [[0u8; SIZE as usize * 4], [255; SIZE as usize * 4]];
    let mut drain = [0; 4096];

    let mut frame = |step: usize, state: &mut State| {
        file.write_all_at(&row[step % 2], 17 * SIZE as u64 * 4)
            .unwrap();
        state.surfaces[index].staged.buffer = Update::Set(buffer.clone());
        state.surfaces[index]
            .damage
            .add(Rect::new(0, 0, SIZE, SIZE));
        apply_commit::<NoHooks>(state, index);
        state.surfaces[index].damage.clear();
        state.dirty.clear();
        display.flush_clients().unwrap();
        while std::io::Read::read(&mut peer, &mut drain).is_ok_and(|n| n > 0) {}
    };
    (0..8).for_each(|step| frame(step, &mut state));
    let before = allocation_totals();
    count_thread_allocations(true);
    (8..108).for_each(|step| frame(step, &mut state));
    count_thread_allocations(false);
    assert_eq!(allocation_totals(), before);
}
