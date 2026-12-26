use super::*;

fn sample(timestamp_ns: u64, id: u64) -> Sample {
    Sample {
        name: "test",
        timestamp_ns,
        duration_ns: None,
        args: [id, 0, 0, 0],
        thread: 1,
        counter: false,
    }
}

fn ids(samples: &[Sample]) -> Vec<u64> {
    samples.iter().map(|event| event.args[0]).collect()
}

#[test]
fn nested_spans_sort_stably_across_the_large_capture_threshold() {
    for count in [16_380, 16_384, 65_536] {
        let mut events: Vec<_> = (0..count)
            .map(|id| Sample {
                name: "nested",
                timestamp_ns: (id / 2) ^ 1,
                duration_ns: Some(123),
                args: [id, 0, 0, 0],
                thread: 1,
                counter: false,
            })
            .collect();

        sort_events(&mut events);

        // Each pair shares a timestamp. Sorting swaps adjacent pairs,
        // keeping both events within each pair in their original order.
        for (index, event) in events.iter().enumerate() {
            assert_eq!(event.args[0], index as u64 ^ 2);
        }
    }
}

#[test]
fn stopping_consumes_only_private_storage_and_keeps_wrapped_lane_order() {
    let mut lanes = [Lane::new(2), Lane::new(3)];
    for id in 0..6 {
        lanes[id / 3].push(sample([0, 7, 7, 7, 10, 4][id], id as u64));
    }
    let stopped = take_private(&mut lanes, 5..10);
    assert_eq!(ids(&stopped), [1, 2, 3]);
    assert_eq!(lanes[0].overwritten, 1);
    assert!(lanes.iter().all(|lane| lane.samples.resident_bytes() == 0));
}

#[test]
fn stopped_cutoffs_keep_ties_in_order_and_share_only_untrimmed_storage() {
    let recording = Pending {
        _reader: ReadsRings(false),
        replay: Default::default(),
        state: PendingState::Live {
            unfiltered: 0,
            workers: Vec::new(),
            worker_tails: Vec::new(),
            frozen: Vec::new(),
            samples: vec![sample(7, 3), sample(2, 1), sample(7, 2), sample(9, 4)],
            started_ns: 1,
            ended_ns: 10,
            copy_ns: 0,
        },
        dropped: 5,
        overwritten: 6,
    }
    .finish();
    let cutoff = |cutoff| {
        Pending {
            _reader: ReadsRings(false),
            replay: Default::default(),
            state: PendingState::Stopped {
                snapshot: recording.clone(),
                cutoff,
            },
            dropped: 5,
            overwritten: 6,
        }
        .finish()
    };
    let suffix = cutoff(7);

    assert_eq!(ids(suffix.samples()), [3, 2, 4]);
    assert_eq!(suffix.started_ns, 7);
    assert_eq!(suffix.ended_ns, 10);
    assert_eq!((suffix.dropped(), suffix.overwritten()), (5, 6));
    assert_eq!(recording.samples().len(), 4);
    assert!(cutoff(10).samples().is_empty());
    assert_eq!(cutoff(11).started_ns, 10);
    assert!(cutoff(u64::MAX).samples().is_empty());
    assert!(std::ptr::eq(cutoff(2).samples(), recording.samples()));
    assert!(!std::ptr::eq(suffix.samples(), &recording.samples()[1..]));
}

#[test]
fn private_and_shared_windows_keep_boundaries_and_equal_time_order() {
    let mut lanes = [Lane::new(4), Lane::new(4)];
    for (id, time) in [1, 5, 10, 7, 7, 4, 9, 10].into_iter().enumerate() {
        lanes[id / 4].push(sample(time, id as u64));
    }

    let window = 5..10;
    let mut copied = copy_private(&lanes, &window, false);
    assert_eq!(ids(&copied), [1, 3, 4, 6]);
    assert_eq!(copied.capacity(), copied.len() + 1);
    append_window(
        &mut copied,
        &[sample(0, 8), sample(7, 9), sample(10, 10)],
        &window,
    );
    sort_events(&mut copied);
    assert_eq!(ids(&copied), [1, 3, 4, 9, 6]);
    assert!(copied.capacity() <= copied.len() + 1);

    let deferred = copy_private(&lanes, &window, true);
    assert_eq!(ids(&deferred), (0..8).collect::<Vec<_>>());
    assert_eq!(deferred.capacity(), deferred.len() + 1);
}

#[test]
fn empty_windows_reserve_only_the_backfill_slot() {
    let mut lanes = [Lane::new(2), Lane::new(0)];
    for window in [0..0, 4..4, 5..10] {
        let copied = copy_private(&lanes, &window, false);
        assert!(copied.is_empty());
        assert_eq!(copied.capacity(), 1);
    }

    lanes[0].push(sample(4, 0));
    lanes[0].push(sample(10, 1));
    let mut copied = copy_private(&lanes, &(5..10), false);
    lanes[0].samples.append_window(&mut copied, &(5..10));
    assert!(copied.is_empty());
    assert_eq!(copied.capacity(), 1);
}

#[test]
fn large_partial_cutoffs_and_worker_tails_have_no_geometric_capacity_slack() {
    // About 49 MiB, matching the reported WM capture. A cutoff immediately
    // after recording starts must not grow the destination to nearly 88 MiB.
    let counts = [357_469, 230_000];
    let count = counts.iter().sum::<usize>();
    let mut next = 0;
    let lanes = counts.map(|count| {
        let mut lane = Lane::new(count);
        for _ in 0..count {
            lane.push(sample(next, next));
            next += 1;
        }
        lane
    });
    let window = 1..count as u64;
    let mut copied = copy_private(&lanes, &window, false);
    assert_eq!(copied.len(), count - 1);
    assert_eq!(copied.capacity(), count);
    assert_eq!(copied[0].args[0], 1);
    assert_eq!(copied.last().unwrap().args[0], count as u64 - 1);

    let worker: Vec<_> = (1..=1280).map(|id| sample(id, id)).collect();
    append_window(&mut copied, &worker, &window);
    assert_eq!(copied.len(), count - 1 + worker.len());
    assert!(copied.capacity() <= copied.len() + 1);
}

#[test]
fn tied_events_remain_chronological_through_wrap_and_freeze() {
    let mut lane = Lane::new(3);
    for id in 0..4 {
        lane.push(sample(7, id));
    }

    assert_eq!(
        ids(&copy_private(std::slice::from_ref(&lane), &(1..9), false)),
        [1, 2, 3]
    );
    lane.freeze();
    lane.push(sample(7, 4));
    let pending = Pending {
        state: PendingState::Live {
            samples: copy_private(std::slice::from_ref(&lane), &(1..9), false),
            workers: Vec::new(),
            worker_tails: Vec::new(),
            frozen: lane.frozen.clone(),
            unfiltered: 0,
            started_ns: 1,
            ended_ns: 9,
            copy_ns: 0,
        },
        dropped: 0,
        overwritten: 1,
        _reader: ReadsRings(false),
        replay: Default::default(),
    };
    assert_eq!(ids(pending.finish_in_memory().samples()), [1, 2, 3, 4]);
    assert_eq!(ids(&take_private(&mut [lane], 1..9)), [1, 2, 3, 4]);
}
#[test]
fn packed_capacity_survives_freeze_and_new_tail() {
    use stilra_sys::opt::with_opt;
    with_opt("profile-lane-mmap", true, || {
        with_opt("profile-lane-packed", true, || {
            let mut lane = Lane::new(128);
            lane.push(sample(1, 1));
            let slot = lane.samples.slot_bytes();
            assert!(slot < size_of::<Sample>());
            let expected = slot * 128;
            assert!(lane.freeze());
            assert_eq!(lane.reserved_bytes(), expected);
            assert_eq!(lane.occupied_bytes(), slot);
            lane.push(sample(2, 2));
            assert_eq!(lane.reserved_bytes(), expected);
            assert_eq!(lane.occupied_bytes(), slot * 2);
        })
    });
}
