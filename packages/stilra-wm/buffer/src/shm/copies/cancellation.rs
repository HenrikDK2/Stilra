use super::*;
use stilra_sys_vulkan::vk::Canvas;
type Job = super::Job<Canvas>;
type ShmCopies = super::ShmCopies<Canvas>;
type Record = super::Record<Canvas>;
use std::sync::{Mutex, OnceLock};

// The first job holds up the worker until the test has cancelled the next job.
static GATE: Mutex<()> = Mutex::new(());
static POPPED: OnceLock<()> = OnceLock::new();

fn blocked(job: Job) -> Done {
    let _ = POPPED.set(());
    let _guard = GATE.lock().unwrap_or_else(|error| error.into_inner());
    run(job)
}

fn job(id: u64) -> Job {
    let file = stilra_sys::memory::anonymous_file().unwrap();
    file.set_len(4096).unwrap();
    Job {
        id,
        surface: 13,
        state: Arc::new(AtomicU8::new(QUEUED)),
        map: Arc::new(Mapping::new(&file, 4096).unwrap()),
        file: Arc::new(file),
        stride: 4096,
        parts: Vec::new(),
        pixel_job: None,
        diff: None,
    }
}

fn enqueue(copies: &mut ShmCopies, job: Job) -> Ticket {
    let record = Record::of(&job, Default::default(), true);
    copies.submit(job, record).unwrap()
}

#[test]
fn queued_copy_releases_its_job_before_returning_staging() {
    let mut copies = ShmCopies::default();
    copies.worker = Some(Background::with_jobs("blocked-copy", blocked).unwrap());
    let gate = GATE.lock().unwrap();
    let running = enqueue(&mut copies, job(0));
    POPPED.wait();
    let queued = job(1);
    let source = queued.map.clone();
    let ticket = enqueue(&mut copies, queued);
    assert_eq!(copies.in_flight(13), 2);
    assert!(matches!(copies.take(&ticket), Prepared::Inline(_)));
    assert_eq!(copies.in_flight(13), 1);
    assert_eq!(
        Arc::strong_count(&source),
        1,
        "the queued job still owns its row targets"
    );

    // A worker can already own a job before its RUNNING store. Its staging
    // must stay charged until completion even if the commit goes away.
    assert!(matches!(copies.take(&running), Prepared::Inline(_)));
    assert_eq!(copies.in_flight(13), 1);
    drop(running);
    drop(gate);
    copies.wait(None);
    assert!(copies.records.is_empty());
}

#[test]
fn truncated_worker_copy_and_inline_retries_fail_until_the_pool_recovers() {
    use std::os::unix::fs::FileExt;

    let mut copy = job(1);
    copy.stride = 8;
    copy.pixel_job = Some(PixelJob {
        source: 0,
        row: 4,
        pixels: PixelStorage::new(8),
    });
    let map = copy.map.clone();
    let file = copy.file.clone();
    file.set_len(0).unwrap();
    let mut copies = ShmCopies::default();
    copies.worker = Some(Background::with_jobs("truncated-copy", run).unwrap());
    let ticket = enqueue(&mut copies, copy);
    copies.wait(None);
    assert!(matches!(copies.take(&ticket), Prepared::Inline(_)));

    let mut out = [0; 8];
    for stride in [8, 4, 8, 4] {
        assert!(!packed::copy_into(&map, &file, 0, stride, 4, &mut out));
    }
    file.write_all_at(b"abcd----efgh", 0).unwrap();
    assert!(packed::copy_into(&map, &file, 0, 8, 4, &mut out));
    assert_eq!(&out, b"abcdefgh");
}
