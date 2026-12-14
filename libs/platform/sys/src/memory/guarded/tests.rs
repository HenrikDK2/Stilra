use crate::memory::{Mapping, anonymous_file};
use std::{
    fs::File,
    hint::black_box,
    os::unix::fs::FileExt,
    sync::{Barrier, mpsc},
};

fn pool() -> (File, Mapping) {
    let file = anonymous_file().unwrap();
    file.write_all_at(&[37; 4 * 4096], 0).unwrap();
    let map = Mapping::new(&file, 4 * 4096).unwrap();
    (file, map)
}

#[test]
fn a_pool_truncated_under_the_reader_stays_unreadable() {
    let (file, map) = pool();
    assert!(map.read_image(0, 4096, 4096, 4, |_| {}));

    file.set_len(0).unwrap();
    let mut sum = 1u64;
    assert!(!map.read_image(0, 4096, 4096, 4, |bytes| {
        sum = bytes.iter().map(|byte| u64::from(*byte)).sum();
    }));
    assert_eq!(sum, 0, "the guard swapped in zero pages");

    for restored in [false, true] {
        if restored {
            file.write_all_at(&[83; 4 * 4096], 0).unwrap();
        }
        assert!(!map.read_image(0, 4096, 4096, 4, |_| {
            panic!("a faulted mapping must not lend its replacement pages");
        }));
        map.discard_resident_pages();
    }
}

#[test]
fn overlapping_readers_both_reject_a_remapped_pool() {
    let (file, map) = pool();
    let (ready, registered) = mpsc::sync_channel(0);
    let (resume, wait) = mpsc::sync_channel(0);

    std::thread::scope(|scope| {
        let mapping = &map;
        let first = scope.spawn(move || {
            mapping.read_image(0, 4096, 4096, 4, |bytes| {
                ready.send(()).unwrap();
                wait.recv().unwrap();
                black_box(bytes[4096]);
            })
        });
        registered.recv().unwrap();
        file.set_len(0).unwrap();
        let second = map.read_image(4096, 4096, 4, 1, |bytes| {
            assert_eq!(black_box(bytes[0]), 0);
        });
        resume.send(()).unwrap();
        assert!(!first.join().unwrap());
        assert!(
            !second,
            "the fault may have been handled by the other guard"
        );
    });
}

#[test]
fn unwinding_a_faulted_reader_keeps_the_pool_unreadable() {
    let (file, map) = pool();
    file.set_len(0).unwrap();
    let panic = std::panic::catch_unwind(|| {
        map.read_image(0, 4096, 4, 1, |bytes| {
            black_box(bytes[0]);
            panic!("reader unwound after the fault");
        });
    });
    assert!(panic.is_err());
    assert!(!map.read_image(0, 4096, 4, 1, |_| {}));
}

#[test]
fn a_fault_rejects_kernel_and_cached_copy_retries() {
    let (file, map) = pool();
    file.set_len(0).unwrap();
    assert!(!map.read_image(0, 4096, 4, 1, |bytes| {
        black_box(bytes[0]);
    }));
    file.write_all_at(&[83; 4 * 4096], 0).unwrap();

    let mut bytes = [99; 8];
    assert!(!map.copy_rows(0, 4096, &mut bytes, 4, 4, 2));
    assert!(!map.copy_packed_rows(0, 4096, 4, &mut bytes));
    assert!(!map.scatter_rows(
        &file,
        0,
        8,
        8,
        [[&mut bytes[..], &mut [], &mut []]].into_iter()
    ));
    assert_eq!(
        bytes, [99; 8],
        "a known fault must not touch the destination"
    );
}

#[test]
fn guarded_rectangles_check_overflow_and_the_last_visible_byte() {
    let file = anonymous_file().unwrap();
    file.write_all_at(b"ab1234--5678", 0).unwrap();
    let map = Mapping::new(&file, 12).unwrap();
    assert!(
        map.try_read_image(2, 6, 4, 2, |bytes| {
            assert_eq!(bytes, b"1234--5678");
        })
        .unwrap()
    );
    // A one-row rectangle has no stride to traverse.
    assert!(
        map.try_read_image(8, usize::MAX, 4, 1, |bytes| {
            assert_eq!(bytes, b"5678");
        })
        .unwrap()
    );
    for (offset, stride, width, rows) in [
        (3, 6, 4, 2),
        (usize::MAX, 4, 4, 1),
        (0, usize::MAX, 4, 2),
        (0, 4, 4, usize::MAX),
        (0, 4, 0, 1),
        (0, 4, 4, 0),
    ] {
        assert!(
            !map.try_read_image(offset, stride, width, rows, |_| {
                panic!("an invalid rectangle must not reach the reader");
            })
            .unwrap()
        );
    }
}

#[test]
fn a_fault_poison_is_local_to_its_mapping() {
    let (file, first) = pool();
    let second = Mapping::new(&file, 4 * 4096).unwrap();
    file.set_len(4096).unwrap();
    assert!(!first.read_image(4096, 4, 4, 1, |bytes| {
        black_box(bytes[0]);
    }));
    assert!(!first.read_image(0, 4, 4, 1, |_| {}));
    assert!(second.read_image(0, 4, 4, 1, |bytes| assert_eq!(bytes, [37; 4])));
}

#[test]
fn nested_readers_both_reject_a_fault_during_the_callback() {
    let (file, map) = pool();
    assert!(!map.read_image(0, 4096, 4096, 4, |outer| {
        assert_eq!(black_box(outer[0]), 37);
        assert!(!map.read_image(4096, 4, 4, 1, |inner| {
            file.set_len(0).unwrap();
            assert_eq!(black_box(inner[0]), 0);
        }));
        // A compiler may retain the earlier byte. Both readers must reject
        // their result regardless of which torn pixels the callback observed.
        black_box(outer[0]);
    }));
}

#[test]
fn simultaneous_faults_survive_guard_slot_reuse() {
    for _ in 0..32 {
        let (file, map) = pool();
        let registered = Barrier::new(5);
        let truncated = Barrier::new(5);
        std::thread::scope(|scope| {
            let readers: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        map.read_image(0, 4096, 4096, 4, |bytes| {
                            registered.wait();
                            truncated.wait();
                            black_box(bytes[3 * 4096]);
                        })
                    })
                })
                .collect();
            registered.wait();
            file.set_len(0).unwrap();
            truncated.wait();
            for reader in readers {
                assert!(!reader.join().unwrap());
            }
        });
    }
}

#[test]
fn unavailable_guard_is_distinct_from_a_fault_and_does_not_poison() {
    // Exhaustion is process-wide. The child runs only this test, leaving every
    // parallel test's guard slots untouched.
    if std::env::var_os("STILRA_GUARD_SLOTS_TEST_CHILD").is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "memory::guarded::tests::unavailable_guard_is_distinct_from_a_fault_and_does_not_poison"])
            .env("STILRA_GUARD_SLOTS_TEST_CHILD", "1")
            .status().unwrap();
        assert!(status.success());
        return;
    }
    let (_file, map) = pool();
    let mut guards = Vec::new();
    while let Ok(guard) = crate::fault_guard::FaultGuard::new(map.base as *mut _, map.len) {
        guards.push(guard);
        assert!(guards.len() <= 32);
    }
    assert_eq!(guards.len(), 32);
    assert!(
        map.try_read_image(0, 4, 4, 1, |_| {
            panic!("an unavailable guard must not reach the reader");
        })
        .is_err()
    );
    assert!(!map.read_image(0, 4, 4, 1, |_| {}));
    drop(guards);
    assert!(
        map.try_read_image(0, 4, 4, 1, |bytes| assert_eq!(bytes, [37; 4]))
            .unwrap()
    );
}

#[test]
fn recovery_keeps_old_readers_failed_while_a_regrown_file_is_read() {
    let (file, map) = pool();
    let (ready, registered) = mpsc::sync_channel(0);
    let (resume, wait) = mpsc::sync_channel(0);
    std::thread::scope(|scope| {
        let mapping = &map;
        let old_reader = scope.spawn(move || {
            mapping.read_image(0, 4096, 4096, 4, |bytes| {
                ready.send(()).unwrap();
                wait.recv().unwrap();
                assert_eq!(black_box(bytes[4096]), 0);
            })
        });
        registered.recv().unwrap();
        file.set_len(0).unwrap();
        assert!(!map.read_image(4096, 4, 4, 1, |bytes| {
            black_box(bytes[0]);
        }));
        file.write_all_at(&[83; 4 * 4096], 0).unwrap();
        let recovered = map.recovery_mapping(&file).unwrap().unwrap();
        assert_eq!(recovered.mapped_bytes(), map.mapped_bytes());
        assert_ne!(recovered.base, map.base);
        assert!(recovered.read_image(4096, 4, 4, 1, |bytes| assert_eq!(bytes, [83; 4])));
        resume.send(()).unwrap();
        assert!(!old_reader.join().unwrap());
        assert!(!map.read_image(4096, 4, 4, 1, |_| {}));
    });
}

#[test]
fn recovery_reports_mapping_errors_and_repeated_truncation() {
    let (file, map) = pool();
    let (unmappable, _writer) = std::io::pipe().unwrap();
    assert!(map.recovery_mapping(&unmappable).unwrap().is_none());
    file.set_len(0).unwrap();
    assert!(!map.read_image(0, 4, 4, 1, |bytes| {
        black_box(bytes[0]);
    }));
    assert!(map.recovery_mapping(&unmappable).is_err());
    for _ in 0..3 {
        let retry = map.recovery_mapping(&file).unwrap().unwrap();
        assert!(!retry.read_image(0, 4, 4, 1, |bytes| {
            black_box(bytes[0]);
        }));
    }
    file.write_all_at(b"abcd----efgh", 0).unwrap();
    let recovered = map.recovery_mapping(&file).unwrap().unwrap();
    assert!(recovered.read_image(0, 8, 4, 2, |bytes| assert_eq!(bytes, b"abcd----efgh")));
    assert!(!map.read_image(0, 4, 4, 1, |_| {}));
}
