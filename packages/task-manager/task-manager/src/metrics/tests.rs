use super::*;

fn row() -> Process {
    Process {
        key: Key {
            pid: 55,
            start_ticks: 100,
        },
        uid: 1000,
        name: "test".into(),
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
    for second in 0..180 {
        for _ in 0..3 {
            sampler.record(Duration::from_secs(second), Point::default());
        }
    }
    assert_eq!(sampler.history.len(), 61);
    let recent = sampler.record(Duration::from_secs(240), Point::default());
    assert_eq!(recent.len(), 1);
}
