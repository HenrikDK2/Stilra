use std::{
    os::unix::fs::FileExt,
    rc::Rc,
    sync::{Mutex, OnceLock},
};
use stilra_sys_vulkan::vk::{Area, Canvas, Device, QuadPipelines};
use wayland_server::Resource;
use wm_buffer::shm::Buffer;
use wm_buffer::shm::copies::{THRESHOLD, Waiting, Way};
use wm_buffer::shm::{
    copies::{Done, Job, run},
    rows,
};
use wm_commit_pixels::lazy::LazyStateOps as _;
use wm_commit_pixels::shm::ShmSurfaceOps as _;
use wm_commit_pixels::shm_copy::ShmCopyStateLocal as _;
use wm_core_api::layout::Rect;
use wm_state::State;

const BURST_W: i32 = 512;
const BURST_H: i32 = 512;

static GATE: Mutex<()> = Mutex::new(());
static POPPED: OnceLock<()> = OnceLock::new();

fn blocked(job: Job<stilra_sys_vulkan::vk::Canvas>) -> Done {
    let _ = POPPED.set(());
    let _guard = GATE.lock().unwrap_or_else(|error| error.into_inner());
    run(job)
}

fn setup_proven_gpu_surface(
    device: Device,
) -> (
    wayland_server::Display<State>,
    State,
    Box<dyn std::any::Any>,
    wayland_server::Client,
    Buffer,
    u32,
) {
    let bounds = Rect::new(0, 0, BURST_W, BURST_H);
    let bytes = BURST_W as usize * BURST_H as usize * 4;
    assert!(bytes >= THRESHOLD);

    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut canvas = Canvas::new(graphics, BURST_W as u32, BURST_H as u32).unwrap();
    let (display, mut state, test_client) = wm_testbed::cursor_state();
    let id = state.surfaces[1].id;
    let client = state.surfaces[1].obj.client().unwrap();
    let buffer = Buffer::test_shm(&client, BURST_W, BURST_H);
    let initial = vec![11u8; bytes];
    buffer.file.write_all_at(&initial, 0).unwrap();

    let mut uploads = canvas.uploads().unwrap();
    uploads
        .texture(id, BURST_W as u32, BURST_H as u32, false)
        .unwrap();
    uploads
        .write(
            id,
            Area {
                x: 0,
                y: 0,
                width: BURST_W as u32,
                height: BURST_H as u32,
            },
            &initial,
            &[],
        )
        .unwrap();
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.reap_completed().unwrap();
    state.render.gpu = Some(wm_state::GpuRenderer::new(wm_gpu::Renderer::new(canvas)));
    state.shm.copies.work_with("burst-test", blocked);

    let surface = &mut state.surfaces[1];
    surface.set_shm_image(bounds, &buffer);
    surface.mapped = true;
    surface.image.upload.lazy = true;
    // Seed proven row-hash baseline (`score > 0` with complete hashes).
    let baseline = rows::diff(&buffer.map, 0, buffer.stride, bounds, &[], 0).unwrap();
    surface.image.upload.rows.seed(baseline.hashes);
    surface.image.upload.rows.compared_pixels(true);
    assert!(surface.image.upload.rows.proven());

    (display, state, Box::new(test_client), client, buffer, id)
}

fn drain_in_flight(state: &mut State, id: u32) {
    while state.shm.copies.in_flight(id) > 0 {
        state.shm.copies.wait(state.render.canvas());
    }
}

#[test]
fn proven_burst_commits_coalesce_without_staging_or_discarding_row_hashes() {
    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let bounds = Rect::new(0, 0, BURST_W, BURST_H);
    let (display, mut state, _test_client, client, buffer, id) = setup_proven_gpu_surface(device);

    let gate = GATE.lock().unwrap();
    let mut waiting = Waiting::default();
    // Job #1: running hash-only job.
    let t1 = state
        .submit_shm_copy(1, &buffer, vec![bounds], true, &mut waiting)
        .unwrap();
    POPPED.wait();
    assert_eq!(state.shm.copies.in_flight(id), 1);

    // Job #2: arrives while Job #1 is running -> must coalesce without detaching staging.
    let t2 = state
        .submit_shm_copy(1, &buffer, vec![bounds], true, &mut waiting)
        .unwrap();
    assert_eq!(state.shm.copies.in_flight(id), 2);
    assert_eq!(
        state.shm.copies.staging_bytes(),
        0,
        "proven burst commit must not detach 44 MiB staging"
    );

    // Job #3 cancels queued Job #2 so intermediate commits never hash/copy.
    let way = state
        .shm
        .copies
        .make_way(id, true, Some(&t2), state.render.canvas());
    let Way::Superseded {
        damage,
        waiting: superseded,
    } = way
    else {
        panic!("the queued copy did not make way");
    };
    assert_eq!(damage, [bounds]);
    waiting = superseded;
    let t3 = state
        .submit_shm_copy(1, &buffer, vec![bounds], true, &mut waiting)
        .unwrap();
    assert_eq!(state.shm.copies.in_flight(id), 2);
    assert_eq!(state.shm.copies.staging_bytes(), 0);

    drop(gate);
    drain_in_flight(&mut state, id);
    assert!(t1.ready() && t2.ready() && t3.ready());

    // Apply Job #1, then superseded Job #2, then coalesced Job #3.
    let res = client
        .create_resource::<wayland_server::protocol::wl_buffer::WlBuffer, _, State>(
            &display.handle(),
            1,
            buffer,
        )
        .unwrap();
    let buffer = res.data::<Buffer>().unwrap();

    state.surfaces[1].damage.clear();
    state.surfaces[1].damage.add(bounds);
    state.shm.applying = Some((id, t1));
    assert!(state.commit_lazily(1, buffer, bounds));
    assert!(state.surfaces[1].damage.is_empty());

    state.surfaces[1].damage.clear();
    state.surfaces[1].damage.add(bounds);
    state.shm.applying = Some((id, t2));
    assert!(state.commit_lazily(1, buffer, bounds));

    // Mutate one row before Job #3 applies to prove real pixel changes are never dropped.
    let changed_row = 17usize;
    buffer
        .file
        .write_all_at(
            &vec![99u8; BURST_W as usize * 4],
            (changed_row * buffer.stride) as u64,
        )
        .unwrap();
    state.surfaces[1].damage.clear();
    state.surfaces[1].damage.add(bounds);
    state.shm.applying = Some((id, t3));
    assert!(state.commit_lazily(1, buffer, bounds));
    assert!(state.surfaces[1].image.upload.rows.proven());
    assert_eq!(
        state.surfaces[1].damage.iter().collect::<Vec<_>>(),
        vec![Rect::new(0, changed_row as i32, BURST_W, 1)]
    );
}
