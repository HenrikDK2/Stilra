use super::*;

#[test]
fn retained_kernel_rows_and_stopped_time() {
    let mut store = Store {
        started_ns: 1,
        stopped_ns: Some(11),
        ..Store::default()
    };
    for i in 0..=MAX_ROWS {
        store.push(Row {
            time_ns: 0,
            tid_kernel: if i < MAX_ROWS / 2 { KERNEL_BIT } else { 1 },
            stack: 0,
            source: 0,
        });
    }

    assert_eq!(store.dropped_rows, MAX_ROWS as u64 / 2);
    assert_eq!(store.kernel_rows, 0);
    assert_eq!(store.running_ns(), 10);
    assert_eq!(store.running_ns(), 10);
}

#[test]
fn failed_launch_ends_starting_state() {
    let mut store = Store {
        status: "starting".into(),
        ..Store::default()
    };
    store.failed(io::Error::other("spawn failed"));
    assert!(store.status.contains("unavailable: spawn failed"));
    assert!(store.stopped_ns.is_some());
}

#[test]
fn release_drops_retained_store() {
    let mut store = Store {
        status: "test".into(),
        ..Store::default()
    };
    store.rows.push(Row {
        time_ns: 1,
        tid_kernel: 1,
        stack: 0,
        source: 0,
    });
    *STORE.lock().unwrap() = Some(store);
    assert!(stats().is_some());

    release();
    assert!(stats().is_none());
}
