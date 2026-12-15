use super::*;

#[test]
fn unit_events_update_the_mark_with_no_process_even_while_closed() {
    let mut run = Run::new();
    let spawns = run.counts().spawns;
    let state = |active: &str| crate::zerotier::units::State {
        unit: "zerotierone.service",
        properties: format!(
            "LoadState=loaded\nUnitFileState=enabled\nActiveState={active}\nWantedBy=multi-user.target\n"
        ),
    };
    let mut sink = Vec::new();
    run.session.unit(&state("inactive"), run.now, &mut |s| {
        sink.push(s);
        true
    });
    assert_eq!(sink.len(), 1);
    assert_eq!(sink[0].health, Health::Stopped);
    assert!(sink[0].visible);
    run.session.unit(&state("active"), run.now, &mut |s| {
        sink.push(s);
        true
    });
    assert!(sink[1].health.running());
    assert_eq!(
        run.counts().spawns,
        spawns,
        "folded from the signal's properties"
    );
    assert!(
        run.session.deadline().is_none(),
        "closed: nothing scheduled"
    );

    let mut other = state("active");
    other.unit = "zerotier-one.service";
    let before = run.session.current.clone();
    run.session.unit(&other, run.now, &mut |_| true);
    assert_eq!(
        run.session.current, before,
        "the other unit name is ignored once one is known"
    );
}

#[test]
fn a_unit_starting_while_open_schedules_one_refresh() {
    let mut run = Run::new();
    run.command(Command::Watch(Watch::Open));
    let stopped = crate::zerotier::units::State {
        unit: "zerotierone.service",
        properties: "LoadState=loaded\nUnitFileState=enabled\nActiveState=inactive\n".into(),
    };
    run.session.unit(&stopped, run.now, &mut |_| true);
    assert!(run.session.deadline().is_none());
    let started = crate::zerotier::units::State {
        properties: "LoadState=loaded\nUnitFileState=enabled\nActiveState=active\n".into(),
        ..stopped
    };
    run.session.unit(&started, run.now, &mut |_| true);
    assert_eq!(run.session.deadline(), Some(run.now + SETTLE));
}

#[test]
fn a_closed_mailbox_ends_the_worker() {
    let mut run = Run::new();
    let step = run
        .session
        .command(Command::Refresh, run.now, &mut |_| false);
    assert!(matches!(step, Step::Quit));
}
