use super::{BTreeMap, Commits, Sample, Surfaces};

fn response(intermediate: u64, source: u64, elapsed: u64) -> Commits {
    let dispatch = 900_000;
    let delivery = 1_000_000;
    let receipt = delivery + elapsed;
    let samples = [
        ("key-dispatch", dispatch, [0, 9, 1, source]),
        ("key-delivery-surface", delivery, [1, 9, 0, dispatch]),
        ("client-commit", 3_000_000, [intermediate, 0, 0, 0]),
        ("client-commit", receipt, [1, 0, 0, 0]),
        ("surface-applied", receipt + 1, [1, 2, receipt, 0]),
        ("frame-surface", receipt + 2, [7, 0, 1, 2]),
    ]
    .map(|(name, timestamp_ns, args)| Sample {
        name,
        timestamp_ns,
        args,
        duration_ns: None,
        thread: 0,
        counter: false,
    });
    let apps = BTreeMap::new();
    let mut surfaces = Surfaces::from_samples(&samples, true, &apps);
    surfaces.write(&mut Vec::new(), 7, 0, None).unwrap()
}

#[test]
fn superseded_receipt_consumes_only_its_own_surface_delivery() {
    let superseded = response(1, 800_000, 6_000_000);
    assert_eq!(superseded.input, None);
    assert_eq!(superseded.device_delay, None);
    let unrelated = response(2, 800_000, 6_000_000);
    assert_eq!(unrelated.input, Some(800_000));
    assert_eq!(unrelated.device_delay, Some(100_000));
}

#[test]
fn response_window_includes_boundary_and_rejects_future_device_clock() {
    let future = response(2, 950_000, 250_000_000);
    assert_eq!(future.input, Some(900_000));
    assert_eq!(future.device_delay, None);
    assert_eq!(response(2, 800_000, 250_000_001).input, None);
}
