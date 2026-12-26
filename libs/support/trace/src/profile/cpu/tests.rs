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
    let _guard = crate::profile::CPU_TEST_LOCK.lock().unwrap();
    start_with(false, |_| panic!("disabled sampler must not launch"));
    assert!(stats().unwrap().status.starts_with("disabled"));

    start_with(true, |_| Err(io::Error::other("spawn failed")));
    let status = stats().unwrap();
    assert!(status.status.contains("unavailable: spawn failed"));
    assert_eq!(status.kernel_included, None);
    assert!(STORE.lock().unwrap().as_ref().unwrap().stopped_ns.is_some());
    assert_eq!(stats().unwrap().running_ns, status.running_ns);
    let mut output = Vec::new();
    export::write_samples(&mut output, "failed-test").unwrap();
    let json = String::from_utf8(output).unwrap();
    assert!(json.contains(r#""drain_cpu_ns":null"#));
    release();
}

#[test]
fn release_drops_retained_store() {
    let _guard = crate::profile::CPU_TEST_LOCK.lock().unwrap();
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
