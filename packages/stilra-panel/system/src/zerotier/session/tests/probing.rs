use super::*;

#[test]
fn the_member_list_refreshes_passively_and_sends_nothing_to_members_until_probing_is_on() {
    let mut run = Run::new();
    run.members();
    for _ in 0..20 {
        run.advance(TICK);
    }
    assert!(run.peers().is_some());
    assert!(
        run.counts().metrics >= 20 && run.counts().neighbors >= 20,
        "passive reads run"
    );
    assert_eq!((run.counts().probes, run.counts().lookups), (0, 0));
    run.probing();
    run.advance(TICK);
    assert_eq!(
        run.counts().probes,
        1,
        "the switch takes effect on the next refresh"
    );
    run.command(Command::Probing(false));
    run.advance(TICK);
    assert_eq!(run.counts().probes, 1);
}
