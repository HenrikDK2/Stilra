//! A burst of commits runs its first and last copy only.

use super::start::should_coalesce_proven;
use super::*;
use stilra_sys_vulkan::vk::Canvas;
type Job = super::Job<Canvas>;
type ShmCopies = super::ShmCopies<Canvas>;
type Record = super::Record<Canvas>;
use std::sync::{Mutex, OnceLock, atomic::AtomicUsize};

static GATE: Mutex<()> = Mutex::new(());
static POPPED: OnceLock<()> = OnceLock::new();
static EXECUTED: AtomicUsize = AtomicUsize::new(0);

fn blocked(job: Job) -> Done {
    let _ = POPPED.set(());
    let _guard = GATE.lock().unwrap_or_else(|error| error.into_inner());
    EXECUTED.fetch_add(1, Ordering::Relaxed);
    run(job)
}

#[test]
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
        let mut record = Record::of(&job, Default::default(), true);
        record.joined = joined;
        record.damage = vec![full];
        copies.submit(job, record).unwrap()
    };

    EXECUTED.store(0, Ordering::Relaxed);
    let mut copies = ShmCopies::default();
    copies.worker = Some(Background::with_jobs("burst-coalesce", blocked).unwrap());
    let other_map = Arc::new(Mapping::lazy(file.clone(), 4096).unwrap());
    let gate = GATE.lock().unwrap();
    let t1 = push(&mut copies, make_job(1), Vec::new());
    POPPED.wait();
    assert!(copies.reading_map(&map));
    assert!(!copies.reading_map(&other_map));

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
        copies.wait(None);
    }

    assert!(!copies.reading_map(&map));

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
