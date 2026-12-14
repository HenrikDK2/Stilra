use super::Availability;

#[test]
fn pending_lookup_allows_the_first_action() {
    let mut availability = Availability::default();
    let command = ["bsdtar".into()];

    assert_eq!(availability.lookup(&command).as_deref(), Some("bsdtar"));
    assert!(availability.allows_action());
    assert!(availability.resolve("bsdtar", true));
    assert!(availability.allows_action());
}

#[test]
fn same_program_reload_preserves_the_result_until_a_fresh_reply() {
    for found in [false, true] {
        let mut availability = Availability::default();
        let command = ["bsdtar".into()];
        assert_eq!(availability.lookup(&command).as_deref(), Some("bsdtar"));
        assert!(availability.resolve("bsdtar", found));

        assert_eq!(availability.lookup(&command).as_deref(), Some("bsdtar"));
        assert_eq!(availability.allows_action(), found);
        assert!(availability.resolve("bsdtar", true));
        assert!(availability.allows_action());
    }
}

#[test]
fn changed_program_ignores_late_results() {
    let mut availability = Availability::default();
    assert_eq!(
        availability
            .lookup(&["previous-archiver".into()])
            .as_deref(),
        Some("previous-archiver")
    );
    assert!(availability.resolve("previous-archiver", true));
    assert_eq!(
        availability.lookup(&["bsdtar".into()]).as_deref(),
        Some("bsdtar")
    );

    assert!(!availability.resolve("previous-archiver", false));
    assert!(availability.allows_action());
    assert!(availability.resolve("bsdtar", false));
    assert!(!availability.allows_action());
    assert!(!availability.resolve("previous-archiver", true));
    assert!(!availability.allows_action());
}

#[test]
fn rejected_lookup_stays_pending_and_can_be_requeued() {
    let mut availability = Availability::default();
    let command = ["bsdtar".into()];

    // Dropping the request models a full queue: no discovery reply will follow.
    assert_eq!(availability.lookup(&command).as_deref(), Some("bsdtar"));
    assert!(availability.allows_action());
    assert_eq!(availability.lookup(&command).as_deref(), Some("bsdtar"));
    assert!(availability.allows_action());
}

#[test]
fn empty_configuration_disables_actions_and_rejects_old_replies() {
    let mut availability = Availability::default();
    assert!(!availability.allows_action());
    assert!(availability.lookup(&[]).is_none());

    for command in [Vec::new(), vec![String::new()]] {
        assert_eq!(
            availability.lookup(&["bsdtar".into()]).as_deref(),
            Some("bsdtar")
        );
        assert!(availability.resolve("bsdtar", true));
        assert!(availability.allows_action());

        assert!(availability.lookup(&command).is_none());
        assert!(!availability.allows_action());
        assert!(!availability.resolve("bsdtar", true));
        assert!(!availability.allows_action());
    }
}
