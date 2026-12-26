//! Exercise the full dump merge with both frozen worker chunks and an unfrozen tail.
use stilra_test::AllocationProbe;
use stilra_trace::profile;

#[global_allocator]
static ALLOCATOR: AllocationProbe = AllocationProbe;

#[test]
fn shared_tail_does_not_double_the_dump_buffer() {
    profile::register_control_thread(|_| false);
    profile::start();
    let cutoff = stilra_sys::time::monotonic_ns();
    // Fill the worker's 32 frozen chunk slots before recording its last event.
    // Keeping one producer alive makes every chunk belong to the same lane.
    let (send, commands) = std::sync::mpsc::channel();
    let (ready, recorded) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        for id in commands {
            profile::interval("excluded", 0, 1, [id; 4]);
            profile::interval("worker", cutoff, 1, [id; 4]);
            ready.send(()).unwrap();
        }
    });
    for id in 0..33 {
        send.send(id).unwrap();
        recorded.recv_timeout(stilra_test::HANG_TIMEOUT).unwrap();
        if id < 32 {
            drop(profile::snapshot_since_deferred(cutoff));
        }
    }

    drop(send);
    worker.join().unwrap();
    for id in 0..4096 {
        profile::interval("local", cutoff, 1, [id; 4]);
    }

    let pending = profile::snapshot_since_deferred(cutoff);
    AllocationProbe::reset();
    let snapshot = pending.finish();
    let largest = AllocationProbe::largest().unwrap();
    assert_eq!(snapshot.samples().len(), 4096 + 33);
    let bytes = std::mem::size_of_val(snapshot.samples());
    assert!(
        largest <= bytes,
        "largest allocation {largest} for {bytes} bytes of samples"
    );
    profile::stop();
}
