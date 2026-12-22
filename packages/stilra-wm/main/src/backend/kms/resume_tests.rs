use super::{RETRY_NS, Wait};

#[stilra_unit::test]
fn a_session_without_an_output_looks_for_one_every_second_and_on_a_uevent() {
    let mut wait = Wait::default();
    assert!(!wait.active());
    assert!(!wait.due(|| panic!("a session that shows frames reads no clock")));

    // A uevent for another connector does not start a search.
    wait.look_now();
    assert!(!wait.active());

    assert_eq!(wait.put_off(5), 5 + RETRY_NS);
    assert!(wait.active());
    assert!(!wait.due(|| 4 + RETRY_NS));
    assert!(wait.due(|| 5 + RETRY_NS));

    wait.look_now();
    assert!(wait.due(|| 6));
    wait.put_off(6);
    assert!(!wait.due(|| 7), "a failed search waits again");
}

#[stilra_unit::test]
fn a_refused_first_frame_is_forgiven_until_the_display_shows_one() {
    let mut wait = Wait::default();
    assert!(!wait.returning(), "a refusal at startup ends the session");
    wait.put_off(1);
    wait.found();
    assert!(!wait.active() && wait.returning());

    // The driver refused it, so the search starts again.
    wait.put_off(2);
    assert!(wait.active() && wait.returning());
    wait.found();
    wait.presented();
    assert!(!wait.active() && !wait.returning());
}
