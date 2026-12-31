#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

fn row() -> Process {
    Process {
        kernel: false,
        parent_pid: 1,
        key: Key {
            pid: 55,
            start_ticks: 100,
        },
        uid: 1000,
        name: "test".into(),
        identity: None,
        packaged_component: false,
        leader_state: 'R',
        status: "Running",
        nice: 0,
        threads: 2,
        cpu: None,
        memory: 400,
        disk: None,
        network: None,
        scope: Scope::Background,
    }
}

#[test]
fn pid_reuse_never_inherits_rates() {
    let mut previous = Reading::default();
    let mut old = row();
    previous.processes.insert(
        old.key,
        Counters {
            ticks: 110,
            bytes: Some(200),
        },
    );
    let next = Counters {
        ticks: 150,
        bytes: Some(720),
    };
    previous.apply(&mut old, next, Some(400), 2.0);
    assert_eq!(old.cpu, Some(10.0));
    assert_eq!(old.disk, Some(260.0));

    let mut replacement = row();
    replacement.key.start_ticks += 1;
    previous.apply(&mut replacement, next, Some(400), 2.0);
    assert_eq!(replacement.cpu, None);
    assert_eq!(replacement.disk, None);
}

#[test]
fn unavailable_or_regressing_counters_produce_no_rates() {
    let mut previous = Reading::default();
    let mut current = row();
    previous.processes.insert(
        current.key,
        Counters {
            ticks: 110,
            bytes: Some(200),
        },
    );
    previous.apply(
        &mut current,
        Counters {
            ticks: 10,
            bytes: Some(150),
        },
        Some(110),
        2.0,
    );
    assert_eq!(current.cpu, None);
    assert_eq!(current.disk, None);
    previous.apply(
        &mut current,
        Counters {
            ticks: 120,
            bytes: None,
        },
        Some(0),
        2.0,
    );
    assert_eq!(current.cpu, None);
    assert_eq!(current.disk, None);
}

#[test]
fn history_is_bounded_by_elapsed_time_even_after_many_manual_refreshes() {
    let mut sampler = Sampler::new();
    let record = |sampler: &mut Sampler, second| {
        sampler.record(DetailPoint {
            at: Duration::from_secs(second),
            ..DetailPoint::default()
        })
    };
    for second in 0..1800 {
        for _ in 0..3 {
            record(&mut sampler, second);
        }
    }
    let (summary, detail) = record(&mut sampler, 1799);
    assert_eq!(detail.history.len(), 451);
    assert_eq!(summary.len(), 31);
    assert_eq!(detail.history[0].at, Duration::from_secs(899));
    assert!(Arc::ptr_eq(&detail.current, detail.history.last().unwrap()));
    let (summary, detail) = record(&mut sampler, 2700);
    assert_eq!(detail.history.len(), 1);
    assert_eq!(summary.len(), 1);
}

#[test]
fn cores_survive_id_gaps_and_hotplug_without_spikes() {
    let parse = |text: &str| system::parse_cpus(text.as_bytes()).unwrap();
    let first = parse("cpu 8 0 0 12 0 0 0 0\ncpu2 1 0 0 9 0 0 0 0\ncpu5 7 0 0 3 0 0 0 0\n");
    let next = parse("cpu 12 0 0 17 0 0 0 0\ncpu5 8 0 0 6 0 0 0 0\ncpu3 4 0 0 11 0 0 0 0\n");
    assert_eq!(
        next.usage(&system::Cpus::default()),
        vec![(3, None), (5, None)]
    );
    assert_eq!(next.usage(&first), vec![(3, None), (5, Some(25.0))]);
    assert_eq!(first.usage(&next), vec![(2, None), (5, None)]);
}

#[test]
fn swap_can_be_disabled_missing_or_in_use() {
    assert_eq!(
        system::parse_memory("SwapTotal: 0 kB\nSwapFree: 0 kB").swap,
        Some((0, 0))
    );
    assert_eq!(system::parse_memory("SwapTotal: 42 kB").swap, None);
    assert_eq!(
        system::parse_memory("SwapTotal: 42 kB\nSwapFree: 40 kB").swap,
        Some((43008, 2048))
    );
}

#[test]
fn kernel_iowait_correction_preserves_valid_core_and_process_cpu() {
    let parse = |values: &str| {
        let stat = format!("cpu {values}\ncpu0 {values}\n");
        system::parse_cpus(stat.as_bytes()).unwrap()
    };
    let mut before = Reading {
        cpu: parse("10 0 5 75 10 0 0 0"),
        ..Reading::default()
    };
    let mut task = row();
    before.processes.insert(
        task.key,
        Counters {
            ticks: 2,
            bytes: None,
        },
    );
    // The kernel reclassified some wait as idle. Total idle still advanced by 15.
    let now = Reading {
        cpu: parse("14 0 6 92 8 0 0 0"),
        ..Reading::default()
    };
    let delta = now
        .cpu
        .aggregate
        .unwrap()
        .since(before.cpu.aggregate.unwrap());
    let point = now.details(&before.cpu, delta, 1.0, details::Details::default(), vec![]);
    assert_eq!(point.summary.cpu, Some(25.0));
    assert_eq!(point.cores, [(0, Some(25.0))]);
    assert_eq!(point.cpu_iowait, None);
    assert_eq!(point.cpu_user, Some(20.0));
    before.apply(
        &mut task,
        Counters {
            ticks: 5,
            bytes: None,
        },
        delta.map(|cpu| cpu.total),
        1.0,
    );
    assert_eq!(task.cpu, Some(15.0));
}
