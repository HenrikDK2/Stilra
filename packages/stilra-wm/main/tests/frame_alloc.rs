//! Isolated process counting the allocations of warm frames of a shown shm window:
//! the texture-only commit and the composed, completed frame. Headless: the KMS
//! `draw_frame` needs a DRM device, which test hosts need not have.

use std::fs::File;
use std::os::unix::fs::FileExt;
use std::sync::Arc;

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
use wm_buffer::{shm::Buffer, staged::Update};
use wm_commit_apply::{CommitHooks, apply::apply_commit};
use wm_commit_pixels::shm_copy::ShmCopyStateOps as _;
use wm_commit_shm::holds::GpuShmHoldsRenderer as _;
use wm_core::layout::Rect;
use wm_gpu_frame::frame_loop::GpuModState as _;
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
const OUTPUT: (i32, i32) = (1920, 1080);

fn counted(run: impl FnOnce()) -> (u64, u64) {
    let before = allocation_totals();
    count_allocations(true);
    run();
    count_allocations(false);
    let after = allocation_totals();
    (after.0 - before.0, after.1 - before.1)
}

#[test]
fn warm_frames_do_not_allocate() {
    let Some(renderer) = wm_testbed::vulkan::renderer(OUTPUT) else {
        println!("skipped: no Vulkan device");
        return;
    };

    let mut scene = wm_testbed::Scene::new(1);
    scene.surface(0, 2);
    let index = scene.surface(0, 3);
    let wm_testbed::Scene {
        mut display,
        mut state,
        mut clients,
    } = scene;
    let mut peer = clients.remove(0).1;
    state.render.gpu = Some(renderer);
    // A surface without a role is read as a cursor candidate.
    state.surfaces[index].drag.role = true;
    let client = state.surfaces[index].obj.client().unwrap();
    let create = |sealed| {
        let raw = Buffer::test_shm(&client, SIZE, SIZE);
        let file = raw.file.clone();

        if sealed {
            stilra_sys::memory::seal_size(&file).unwrap();
        }

        let buffer = client
            .create_resource::<WlBuffer, _, State>(&display.handle(), 1, raw)
            .unwrap();

        (file, buffer)
    };
    // An unsealed pool is never imported, so its commits copy on the CPU or, when
    // large, on the copy thread. A sealed one is held for the GPU where it can be.
    let (unsealed, sealed) = (create(false), create(true));

    let row = [[0u8; SIZE as usize * 4], [255; SIZE as usize * 4]];
    let mut drain = [0; 4096];
    let poll = state.sync.poll.clone();

    // `deferred` takes the path of a large commit: the copy thread diffs it first.
    let mut held = 0;
    let mut frame = |step: usize,
                     (file, buffer): &(Arc<File>, WlBuffer),
                     deferred,
                     state: &mut State,
                     totals: &mut [(u64, u64); 2]| {
        file.write_all_at(&row[step % 2], 17 * SIZE as u64 * 4)
            .unwrap();
        let commit = counted(|| {
            state.surfaces[index].staged.buffer = Update::Set(buffer.clone());
            state.surfaces[index]
                .damage
                .add(Rect::new(0, 0, SIZE, SIZE));

            if deferred {
                let copy = state.start_shm_copy(index, true, |_, _| false);
                let copy = copy.expect("a large commit of a shown surface copies off the loop");

                while !copy.ready() {
                    state.shm.copies.wait(state.render.canvas());
                }

                state.shm.applying = Some((state.surfaces[index].id, copy));
            }

            apply_commit::<NoHooks>(state, index);
        });
        let id = state.surfaces[index].id;
        held += usize::from(state.render.gpu.as_ref().unwrap().holds_shm(id));
        let surface = &mut state.surfaces[index];
        surface.mapped = true;
        surface.rect = Some(Rect::new(0, 0, SIZE, SIZE));
        surface.decoration.border = false;
        state.dirty.add(Rect::new(0, 0, SIZE, SIZE));
        let compose = counted(|| {
            state.headless_compose(&poll).unwrap();
            let gpu = state.render.gpu.as_ref().unwrap();
            assert!(gpu.core.pending.is_some(), "every step composes a frame");
            gpu.core.canvas.completed().unwrap();
            state.gpu_complete(&poll, 120).unwrap();
        });
        state.surfaces[index].damage.clear();
        for (total, frame) in totals.iter_mut().zip([commit, compose]) {
            total.0 += frame.0;
            total.1 += frame.1;
        }
        display.flush_clients().unwrap();
        while std::io::Read::read(&mut peer, &mut drain).is_ok_and(|n| n > 0) {}
    };

    for (buffer, deferred) in [(&unsealed, false), (&unsealed, true), (&sealed, false)] {
        let mut totals = [(0, 0); 2];
        (0..16).for_each(|step| frame(step, buffer, deferred, &mut state, &mut totals));
        totals = [(0, 0); 2];
        (16..116).for_each(|step| frame(step, buffer, deferred, &mut state, &mut totals));
        assert_eq!(
            totals,
            [(0, 0); 2],
            "commit and compose allocations, deferred: {deferred}"
        );
    }

    // A buffer is imported from its second commit on.
    let imports = state.render.gpu.as_ref().unwrap().copies_shm();
    assert_eq!(held, if imports { 115 } else { 0 }, "GPU-held commits");

    let lazy = state.surfaces[index].image.upload.lazy;
    assert!(lazy, "the measured commits go straight to the texture");
}
