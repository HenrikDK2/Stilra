//! A dump with a registered control thread: private lanes are read on that thread only, the
//! shared copy, sort and render run elsewhere. Own binary: registration is process-global.
use stilra_trace::profile;

#[test]
fn deferred_dump_renders_off_the_control_thread() {
    profile::register_control_thread(|name| name == "urgent");
    profile::start();
    stilra_trace::instant!("urgent");
    stilra_trace::instant!("ordinary");

    // Control thread: pre-copy and ring accounting (both touch the private lanes).
    let started = stilra_sys::time::monotonic_ns();
    let mut pending = profile::snapshot_deferred();
    pending.backfill_interval("dump-block", started, [0; 4]);
    let (reserved, _, occupied) = profile::ring_bytes();
    assert!(reserved > 0 && occupied > 0);

    // Worker: finishing needs no control-thread access.
    let snapshot = std::thread::spawn(move || pending.finish()).join().unwrap();
    let names: Vec<_> = snapshot
        .samples()
        .iter()
        .map(|sample| sample.name)
        .collect();
    assert!(
        names.contains(&"urgent") && names.contains(&"ordinary"),
        "{names:?}"
    );
    let block = snapshot
        .samples()
        .iter()
        .find(|sample| sample.name == "dump-block")
        .expect("backfilled dump block");
    assert!(block.duration_ns.is_some());

    let mut out = Vec::new();
    snapshot.write_chrome(&mut out).unwrap();
    assert!(!out.is_empty());

    // A second dump can still be waiting for shared producers when stop runs.
    std::thread::spawn(|| stilra_trace::instant!("worker"))
        .join()
        .unwrap();
    let pending = profile::snapshot_deferred();
    let rings = profile::ring_bytes();
    let stopped = profile::stop();
    assert_eq!(profile::ring_bytes(), rings);

    let deferred = std::thread::spawn(move || pending.finish()).join().unwrap();
    let events = |snapshot: &profile::Snapshot| {
        snapshot
            .samples()
            .iter()
            .map(|sample| sample.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(events(&deferred), ["urgent", "ordinary", "worker"]);
    assert_eq!(events(&stopped), events(&deferred));
    assert!(std::ptr::eq(stopped.samples(), profile::stop().samples()));

    profile::start();
    assert_eq!(profile::ring_bytes(), (reserved, 0, 0));
    stilra_trace::instant!("restart");
    assert_eq!(events(&profile::stop()), ["restart"]);
    // One event, stored packed or not.
    assert!((1..=size_of::<profile::Sample>()).contains(&profile::ring_bytes().2));
    assert_eq!(events(&stopped), events(&deferred));

    profile::start();
    let cutoff = stilra_sys::time::monotonic_ns();
    profile::interval("before", 0, 7, [0; 4]);
    profile::interval("after", u64::MAX, 7, [0; 4]);
    profile::interval("inside", cutoff, 7, [0; 4]);
    std::thread::spawn(move || {
        profile::interval("worker-before", 0, 7, [0; 4]);
        profile::interval("worker-after", u64::MAX, 7, [0; 4]);
        profile::interval("worker-inside", cutoff, 7, [0; 4]);
    })
    .join()
    .unwrap();
    let mut full = profile::snapshot_deferred();
    let rolling = profile::snapshot_since_deferred(cutoff);
    full.backfill_interval("early-dump", 0, [0; 4]);
    full.backfill_interval("late-dump", u64::MAX, [0; 4]);
    assert_eq!(
        events(&full.finish()),
        ["early-dump", "inside", "worker-inside", "late-dump"]
    );
    assert_eq!(events(&rolling.finish()), ["inside", "worker-inside"]);
    let pending = profile::snapshot_deferred();
    let future = profile::snapshot_since_deferred(u64::MAX);
    assert!(future.finish().samples().is_empty());
    assert_eq!(events(&profile::stop()), ["inside", "worker-inside"]);
    profile::start();
    std::thread::spawn(|| stilra_trace::instant!("next-generation"))
        .join()
        .unwrap();
    let prior = pending.finish();
    assert_eq!(events(&prior), ["inside", "worker-inside"]);
    assert_eq!(prior.overwritten(), 0);
    profile::stop();
}
