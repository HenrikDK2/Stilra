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
    profile::stop();
}
