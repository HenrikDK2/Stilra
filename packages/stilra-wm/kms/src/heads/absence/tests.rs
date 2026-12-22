use super::*;

const AWAKE: bool = false;
const ASLEEP: bool = true;

#[test]
fn a_monitor_pulled_out_while_the_screens_are_on_is_gone_at_once() {
    let mut absence = Absence::default();
    assert_eq!(absence.unplugged(&[1, 2], &[1], (AWAKE, 10)), [2]);
    assert_eq!(absence.due(), None);
}

#[test]
fn a_monitor_that_drops_off_in_standby_gets_time_to_return() {
    let mut absence = Absence::default();
    assert!(absence.unplugged(&[1, 2], &[], (ASLEEP, 10)).is_empty());
    assert_eq!(
        absence.due(),
        None,
        "no time passes while the screens are off"
    );

    assert!(absence.unplugged(&[1, 2], &[], (AWAKE, 1000)).is_empty());
    assert_eq!(absence.due(), Some(1000 + RETURN_NS));

    // One is back, the other one was unplugged meanwhile.
    assert!(absence.unplugged(&[1, 2], &[1], (AWAKE, 2000)).is_empty());
    let late = 1000 + RETURN_NS;
    assert!(
        absence
            .unplugged(&[1, 2], &[1], (AWAKE, late - 1))
            .is_empty()
    );
    assert_eq!(absence.unplugged(&[1, 2], &[1], (AWAKE, late)), [2]);
    assert_eq!(absence.due(), None);
}

#[test]
fn screens_that_go_off_again_stop_the_clock() {
    let mut absence = Absence::default();
    absence.unplugged(&[1], &[], (ASLEEP, 0));
    absence.unplugged(&[1], &[], (AWAKE, 10));
    absence.unplugged(&[1], &[], (ASLEEP, 20));
    assert_eq!(absence.due(), None);

    let later = 10 * RETURN_NS;
    assert!(absence.unplugged(&[1], &[], (AWAKE, later)).is_empty());
    assert_eq!(absence.due(), Some(later + RETURN_NS));
}

#[test]
fn a_monitor_that_returned_is_gone_at_once_the_next_time() {
    let mut absence = Absence::default();
    absence.unplugged(&[1], &[], (ASLEEP, 0));
    absence.unplugged(&[1], &[1], (AWAKE, 10));
    assert_eq!(absence.unplugged(&[1], &[], (AWAKE, 20)), [1]);
}
