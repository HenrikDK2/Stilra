//! Abandoned tickets must release only jobs still owned by the queue.

use super::*;
use stilra_sys_vulkan::vk::Canvas;
type Job = super::Job<Canvas>;
type ShmCopies = super::ShmCopies<Canvas>;
type Record = super::Record<Canvas>;
type Part = super::Part<Canvas>;
use std::sync::{Mutex, OnceLock};

const PIXEL_BYTES: usize = 8 << 20;

fn job(id: u64, bytes: usize) -> Job {
    // Sealed pitched rows exercise copy ownership without kernel-mediated reads.
    let source_bytes = bytes.max(4096) / 4096 * 4100;
    let file = stilra_sys::memory::anonymous_file().unwrap();
    file.set_len(source_bytes as u64).unwrap();
    stilra_sys::memory::seal_size(&file).unwrap();
    Job {
        id,
        surface: 13,
        state: Arc::new(AtomicU8::new(QUEUED)),
        map: Arc::new(Mapping::new(&file, source_bytes).unwrap()),
        file: Arc::new(file),
        stride: 4100,
        parts: Vec::new(),
        pixel_job: (bytes != 0).then(|| PixelJob {
            source: 0,
            row: 4096,
            pixels: PixelStorage::new(bytes),
        }),
        diff: None,
    }
}

fn enqueue(copies: &mut ShmCopies, job: Job) -> Ticket {
    let mut record = Record::of(&job, Default::default(), true);
    record.pixel_size = job
        .pixel_job
        .as_ref()
        .map(|pixels| (1024, (pixels.pixels.len() / 4096) as i32));
    copies.submit(job, record).unwrap()
}

fn finish(copies: &mut ShmCopies) {
    while copies.records.iter().any(Record::in_flight) {
        copies.wait(None);
    }
}

static BEFORE_GATE: Mutex<()> = Mutex::new(());
static BEFORE_POPPED: OnceLock<()> = OnceLock::new();

fn before_claim(job: Job) -> Done {
    let _ = BEFORE_POPPED.set(());
    let _guard = BEFORE_GATE
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    run(job)
}

#[test]
fn sweep_withdraws_queued_pixels_but_keeps_a_job_popped_before_running() {
    let mut copies = ShmCopies::default();
    copies.worker = Some(Background::with_jobs("orphan-queued", before_claim).unwrap());
    let gate = BEFORE_GATE.lock().unwrap();
    let popped = job(0, PIXEL_BYTES);
    let popped_source = Arc::downgrade(&popped.map);
    let popped_state = popped.state.clone();
    let popped_ticket = enqueue(&mut copies, popped);
    BEFORE_POPPED.wait();

    let queued = job(1, PIXEL_BYTES);
    let queued_source = Arc::downgrade(&queued.map);
    let queued_state = queued.state.clone();
    let queued_ticket = enqueue(&mut copies, queued);
    assert_eq!(copies.bytes(), 2 * PIXEL_BYTES);
    drop(queued_ticket);
    copies.sweep(None);
    assert_eq!(copies.bytes(), PIXEL_BYTES);
    assert!(queued_source.upgrade().is_none());
    assert_eq!(copies.records.len(), 1);

    drop(popped_ticket);
    copies.sweep(None);
    assert_eq!(popped_state.load(Ordering::Acquire), QUEUED);
    assert!(popped_source.upgrade().is_some());
    assert_eq!(copies.bytes(), PIXEL_BYTES);
    assert_eq!(copies.in_flight(13), 1);

    drop(gate);
    finish(&mut copies);
    assert_eq!(queued_state.load(Ordering::Acquire), QUEUED);
    assert_eq!(popped_state.load(Ordering::Acquire), RUNNING);
    assert!(popped_source.upgrade().is_none());
    assert_eq!(copies.bytes(), 0);
    assert!(copies.records.is_empty());
}

static JOINED_GATE: Mutex<()> = Mutex::new(());
static JOINED_POPPED: OnceLock<()> = OnceLock::new();

fn before_joined(job: Job) -> Done {
    let _ = JOINED_POPPED.set(());
    let _guard = JOINED_GATE
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    run(job)
}

#[test]
fn sweep_preserves_live_tickets_and_superseded_waiters() {
    let mut copies = ShmCopies::default();
    copies.worker = Some(Background::with_jobs("orphan-joined", before_joined).unwrap());
    let gate = JOINED_GATE.lock().unwrap();
    let first = enqueue(&mut copies, job(0, 0));
    JOINED_POPPED.wait();

    let superseded = enqueue(&mut copies, job(1, 0));
    assert!(copies.cancel_queued(superseded.id));
    copies.records[1].superseded = true;
    let replacement = job(2, 0);
    let source = Arc::downgrade(&replacement.map);
    let replacement = enqueue(&mut copies, replacement);
    copies.records[2].joined.push(superseded.ready.clone());
    drop(replacement);
    let live = enqueue(&mut copies, job(3, PIXEL_BYTES));

    copies.sweep(None);
    assert!(source.upgrade().is_some());
    assert_eq!(copies.records.len(), 4);
    assert!(!superseded.ready());
    assert!(!live.ready());

    drop(gate);
    finish(&mut copies);
    assert!(superseded.ready());
    assert!(live.ready());
    assert!(source.upgrade().is_none());
    assert!(matches!(copies.take(&superseded), Prepared::Superseded));
    let Prepared::Pixels { pixels, .. } = copies.take(&live) else {
        panic!("the live copy was abandoned");
    };
    assert_eq!(pixels.len(), PIXEL_BYTES);
    assert!(pixels.iter().all(|byte| *byte == 0));
    drop(first);
    copies.sweep(None);
    assert!(copies.records.is_empty());
}

static DONE_GATE: Mutex<()> = Mutex::new(());
static DONE_READY: OnceLock<usize> = OnceLock::new();

fn before_completion(job: Job) -> Done {
    let done = run(job);
    let bytes = done.pixels.as_ref().map_or(0, PixelStorage::resident_bytes);
    let _ = DONE_READY.set(bytes);
    let _guard = DONE_GATE.lock().unwrap_or_else(|error| error.into_inner());
    done
}

#[test]
fn sweep_keeps_running_bytes_until_completion_is_collected() {
    let mut copies = ShmCopies::default();
    copies.worker = Some(Background::with_jobs("orphan-running", before_completion).unwrap());
    let gate = DONE_GATE.lock().unwrap();
    let running = job(0, PIXEL_BYTES);
    let state = running.state.clone();
    let ticket = enqueue(&mut copies, running);
    assert_eq!(*DONE_READY.wait(), PIXEL_BYTES);
    assert_eq!(state.load(Ordering::Acquire), RUNNING);

    drop(ticket);
    copies.sweep(None);
    assert_eq!(copies.bytes(), PIXEL_BYTES);
    assert_eq!(copies.in_flight(13), 1);
    drop(gate);
    finish(&mut copies);
    assert_eq!(copies.bytes(), 0);
    assert!(copies.records.is_empty());
}

static STAGING_GATE: Mutex<()> = Mutex::new(());
static STAGING_POPPED: OnceLock<()> = OnceLock::new();

fn before_staging(job: Job) -> Done {
    let _ = STAGING_POPPED.set(());
    let _guard = STAGING_GATE
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    run(job)
}

#[test]
fn sweep_returns_queued_staging_after_releasing_the_worker_target() {
    use stilra_sys_vulkan::vk::{Device, QuadPipelines};

    let device = match Device::open(0) {
        Ok(device) => device,
        Err(error) => {
            eprintln!("skipped: production Vulkan unavailable: {error}");
            return;
        }
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut canvas = Canvas::new(graphics, 1, 1).unwrap();
    let mut copies = ShmCopies::default();
    copies.worker = Some(Background::with_jobs("orphan-staging", before_staging).unwrap());
    let gate = STAGING_GATE.lock().unwrap();
    let first = enqueue(&mut copies, job(0, 0));
    STAGING_POPPED.wait();

    let mut rows = canvas.commit_detach(13, PIXEL_BYTES).unwrap();
    rows.target().unwrap().bytes().fill(0x5a);
    let mut queued = job(1, PIXEL_BYTES);
    queued.pixel_job = None;
    queued.parts.push(Part {
        source: 0,
        row: 4096,
        target: rows.target().unwrap(),
    });
    let ticket = enqueue(&mut copies, queued);
    copies.records.last_mut().unwrap().regions = vec![(Rect::new(0, 0, 1024, 2048), rows)];
    assert_eq!(copies.bytes(), PIXEL_BYTES);

    drop(ticket);
    copies.sweep(Some(&mut canvas));
    assert_eq!(copies.bytes(), 0);
    assert_eq!(canvas.memory().commit_capacities[3], PIXEL_BYTES);
    let mut returned = canvas.commit_detach(13, PIXEL_BYTES).unwrap();
    assert!(
        returned
            .target()
            .unwrap()
            .bytes()
            .iter()
            .all(|byte| *byte == 0x5a)
    );
    canvas.commit_return(13, returned);

    drop(first);
    drop(gate);
    finish(&mut copies);
    assert!(copies.records.is_empty());
}

static PUBLIC_GATE: Mutex<()> = Mutex::new(());

fn before_public(job: Job) -> Done {
    let _guard = PUBLIC_GATE
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    run(job)
}

// Through `copy_image`, whose handles come from the pool: a pooled job is swept like any other.
#[test]
fn sweep_frees_finished_and_queued_jobs_with_pooled_handles() {
    let display = wayland_server::Display::<()>::new().unwrap();
    let client = crate::shm::tests::client(&display);
    let buffer = Buffer::test_shm(&client, 1024, 1024);
    let poll = stilra_sys::event::Poll::new().unwrap();
    let wake = Wake {
        poll: &poll,
        token: 1,
    };
    let copy = |copies: &mut ShmCopies| {
        copies
            .copy_image(13, &buffer, (1024, 1024), true, &wake)
            .unwrap()
    };
    let mut copies = ShmCopies::default();
    copies.worker = Some(Background::with_jobs("orphan-pooled", before_public).unwrap());

    for _ in 0..3 {
        let ticket = copy(&mut copies);
        finish(&mut copies);
        assert!(ticket.ready());
        drop(ticket);
        copies.sweep(None);
        assert_eq!((copies.records.len(), copies.bytes()), (0, 0));
    }

    let gate = PUBLIC_GATE.lock().unwrap();
    // The gate keeps the worker from finishing `running`, so `queued` stays queued.
    let running = copy(&mut copies);
    let queued = copy(&mut copies);
    drop(queued);
    copies.sweep(None);
    assert_eq!((copies.records.len(), copies.bytes()), (1, PIXEL_BYTES / 2));

    drop(gate);
    finish(&mut copies);
    drop(running);
    copies.sweep(None);
    assert_eq!((copies.records.len(), copies.bytes()), (0, 0));
}
