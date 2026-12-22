use super::*;
use std::os::unix::fs::FileExt;
use std::rc::Rc;
use std::sync::atomic::AtomicUsize;
use std::sync::{Mutex, OnceLock};
use stilra_sys_vulkan::vk::{Area, Canvas, Device, QuadPipelines};

const BURST_W: i32 = 512;
const BURST_H: i32 = 512;

static GATE_PURE: Mutex<()> = Mutex::new(());
static POPPED_PURE: OnceLock<()> = OnceLock::new();
static EXECUTED: AtomicUsize = AtomicUsize::new(0);

fn blocked_pure(job: Job) -> Done {
    let _ = POPPED_PURE.set(());
    let _guard = GATE_PURE.lock().unwrap_or_else(|error| error.into_inner());
    EXECUTED.fetch_add(1, Ordering::Relaxed);
    run(job)
}

static GATE: Mutex<()> = Mutex::new(());
static POPPED: OnceLock<()> = OnceLock::new();

fn blocked(job: Job) -> Done {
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
    assert!(bytes >= super::super::THRESHOLD);

    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut canvas = Canvas::new(graphics, BURST_W as u32, BURST_H as u32).unwrap();
    let (display, mut state, test_client) = crate::backend::kms::cursor_state();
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
    drop(uploads.paint().submit().unwrap());
    canvas.reap_completed().unwrap();
    state.render.gpu = Some(crate::gpu::Renderer::new(wm_gpu::Renderer::new(canvas)));
    state.shm.copies.worker = Some(Background::with_jobs("burst-test", blocked).unwrap());

    let surface = &mut state.surfaces[1];
    surface.set_shm_image(bounds, &buffer);
    surface.mapped = true;
    surface.image.upload.lazy = true;
    // Seed proven row-hash baseline (`score > 0` with complete hashes).
    let baseline = diff::diff(&buffer.map, 0, buffer.stride, bounds, &[], 0).unwrap();
    surface.image.upload.rows.seed(baseline.hashes);
    surface.image.upload.rows.compared_pixels(true);
    assert!(surface.image.upload.rows.proven());

    (display, state, Box::new(test_client), client, buffer, id)
}

fn drain_in_flight(state: &mut State, id: u32) {
    while state.shm.copies.in_flight(id) > 0 {
        let fd = state.shm.copies.worker.as_ref().unwrap().as_fd();
        assert!(stilra_sys::event::wait_readable(fd, std::time::Duration::from_secs(5)).unwrap());
        state.shm.copies.collect(state.render.gpu.as_mut());
    }
}

#[stilra_unit::test]
fn burst_coalescing_predicate_and_queue_skip_intermediate_commits_without_gpu() {
    let full = Rect::new(0, 0, 512, 512);
    let partial = Rect::new(0, 0, 64, 64);
    assert!(should_coalesce_proven(1, true, &[full], full));
    assert!(!should_coalesce_proven(0, true, &[full], full));
    assert!(!should_coalesce_proven(1, false, &[full], full));
    assert!(!should_coalesce_proven(1, true, &[partial], full));
    assert!(!should_coalesce_proven(1, true, &[partial], partial));

    let file = Arc::new(stilra_sys::memory::anonymous_file().unwrap());
    file.set_len(4096).unwrap();
    let map = Arc::new(Mapping::lazy(file.clone(), 4096).unwrap());
    let make_job = |id: u64| Job {
        id,
        surface: 7,
        state: Arc::new(AtomicU8::new(QUEUED)),
        file: file.clone(),
        map: map.clone(),
        stride: 64,
        parts: Vec::new(),
        pixel_job: None,
        diff: None,
    };
    let push = |copies: &mut ShmCopies, job: Job, joined: Vec<Rc<Cell<bool>>>| {
        let ready = Rc::new(Cell::new(false));
        let ticket = Ticket {
            id: job.id,
            ready: ready.clone(),
        };
        copies.records.push(Record {
            id: job.id,
            surface: job.surface,
            state: job.state.clone(),
            ready,
            joined,
            damage: vec![full],
            regions: Vec::new(),
            pixel_size: None,
            pixels: None,
            result: None,
            plain: true,
            superseded: false,
            diff: None,
        });
        copies.worker.as_ref().unwrap().submit(job);
        ticket
    };

    EXECUTED.store(0, Ordering::Relaxed);
    let mut copies = ShmCopies::default();
    copies.worker = Some(Background::with_jobs("burst-coalesce", blocked_pure).unwrap());
    let gate = GATE_PURE.lock().unwrap();
    let t1 = push(&mut copies, make_job(1), Vec::new());
    POPPED_PURE.wait();

    // Commits 2, 3, 4 arrive in a burst while commit 1 is running: 2 and 3 are
    // cancelled and superseded so only commit 1 and commit 4 execute on the worker.
    let t2 = push(&mut copies, make_job(2), Vec::new());
    assert!(copies.cancel_queued(t2.id));
    let mut joined = Vec::new();
    {
        let r2 = copies.records.iter_mut().find(|r| r.id == t2.id).unwrap();
        r2.superseded = true;
        joined.push(r2.ready.clone());
    }
    let t3 = push(&mut copies, make_job(3), joined);
    assert!(copies.cancel_queued(t3.id));
    let mut joined = Vec::new();
    {
        let r3 = copies.records.iter_mut().find(|r| r.id == t3.id).unwrap();
        r3.superseded = true;
        joined.push(r3.ready.clone());
        joined.append(&mut r3.joined);
    }
    let t4 = push(&mut copies, make_job(4), joined);

    drop(gate);
    while copies.in_flight(7) > 0 {
        let fd = copies.worker.as_ref().unwrap().as_fd();
        assert!(stilra_sys::event::wait_readable(fd, std::time::Duration::from_secs(5)).unwrap());
        copies.collect(None);
    }

    assert_eq!(
        EXECUTED.load(Ordering::Relaxed),
        2,
        "only initial and final burst commits should run on the worker"
    );
    assert!(t1.ready() && t2.ready() && t3.ready() && t4.ready());
    assert!(matches!(copies.take(&t2), Prepared::Superseded));
    assert!(matches!(copies.take(&t3), Prepared::Superseded));
    assert!(matches!(
        copies.take(&t4),
        Prepared::Copied {
            regions,
            diff: None,
            ..
        } if regions.is_empty()
    ));
    let _ = copies.take(&t1);
}

#[stilra_unit::test]
fn proven_burst_commits_coalesce_without_staging_or_discarding_row_hashes() {
    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let bounds = Rect::new(0, 0, BURST_W, BURST_H);
    let (display, mut state, _test_client, client, buffer, id) = setup_proven_gpu_surface(device);

    let gate = GATE.lock().unwrap();
    let mut joined = Vec::new();
    // Job #1: running hash-only job.
    let t1 = state
        .submit_shm_copy(1, &buffer, vec![bounds], true, &mut joined)
        .unwrap();
    POPPED.wait();
    assert_eq!(state.shm.copies.in_flight(id), 1);

    // Job #2: arrives while Job #1 is running -> must coalesce without detaching staging.
    let t2 = state
        .submit_shm_copy(1, &buffer, vec![bounds], true, &mut joined)
        .unwrap();
    assert_eq!(state.shm.copies.in_flight(id), 2);
    assert_eq!(
        state.shm.copies.bytes(),
        0,
        "proven burst commit must not detach 44 MiB staging"
    );

    // Job #3 cancels queued Job #2 so intermediate commits never hash/copy.
    assert!(state.shm.copies.cancel_queued(t2.id));
    let rec2 = state
        .shm
        .copies
        .records
        .iter_mut()
        .find(|r| r.id == t2.id)
        .unwrap();
    rec2.superseded = true;
    joined.push(rec2.ready.clone());
    let t3 = state
        .submit_shm_copy(1, &buffer, vec![bounds], true, &mut joined)
        .unwrap();
    assert_eq!(state.shm.copies.in_flight(id), 2);
    assert_eq!(state.shm.copies.bytes(), 0);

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
