use super::*;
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
        joined: Vec::new(),
        damage: Vec::new(),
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
    let worker = copies.worker.as_ref().unwrap();
    assert!(
        stilra_sys::event::wait_readable(worker.as_fd(), std::time::Duration::from_secs(5))
            .unwrap()
    );
    copies.collect(None);
    assert!(copies.records.is_empty());
}
