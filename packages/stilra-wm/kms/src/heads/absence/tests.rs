use super::*;

const SECOND: u64 = 1_000_000_000;

#[test]
fn a_monitor_pulled_out_of_a_running_desktop_is_gone_at_once() {
    let started = 10 * SECOND;
    assert_eq!(
        verdict(Some(started), started + 60 * SECOND),
        Verdict::Unplugged
    );
}

#[test]
fn a_monitor_that_no_look_missed_in_standby_still_gets_time_to_return() {
    // Sleep, no look, wake, and the first look finds it missing.
    let woke = 100 * SECOND;
    let look = woke + SECOND / 10;
    let until = woke + RETURN_NS;
    assert_eq!(verdict(Some(woke), look), Verdict::Wait(until));
    // It comes back after three seconds: until then it never counts as unplugged.
    assert_eq!(verdict(Some(woke), woke + 3 * SECOND), Verdict::Wait(until));

    // This one was unplugged while the screens were off.
    assert_eq!(verdict(Some(woke), until), Verdict::Unplugged);
}

#[test]
fn no_time_passes_while_the_screens_are_off() {
    assert_eq!(verdict(None, 0), Verdict::Asleep);
    assert_eq!(verdict(None, u64::MAX), Verdict::Asleep);

    // Screens that go off again start the time anew at the next wake.
    let woke = 200 * SECOND;
    assert_eq!(verdict(Some(woke), woke), Verdict::Wait(woke + RETURN_NS));
}
