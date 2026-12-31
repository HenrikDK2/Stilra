use super::*;

#[test]
fn preserve_only_the_wanted_slots_for_every_overlap() {
    for keep in [0, 1, 3, 4] {
        let mut slots = Slots::default();
        let requests: Vec<_> = (0..4).map(|i| slots.issue(i)).collect();
        slots.begin();
        for i in 0..keep {
            assert!(slots.want(i));
        }
        slots.cancel_unwanted();
        for (i, (token, live)) in requests.iter().enumerate() {
            assert_eq!(live.load(Ordering::Relaxed) == *token, i < keep);
            assert!(slots.matches(i, *token));
        }
    }
}

#[test]
fn reversal_never_revives_a_cancelled_request() {
    let mut slots = Slots::default();
    let (old, _) = slots.issue(0);
    slots.begin();
    slots.cancel_unwanted();
    assert!(!slots.want(0));
    assert!(slots.matches(0, old));
    assert!(!slots.current(0));
    let (new, _) = slots.issue(0);
    assert_ne!(new, old);
    assert!(!slots.matches(0, old));
    assert!(slots.matches(0, new));
}

#[test]
fn generation_reset_cancels_previously_retained_jobs() {
    let mut slots = Slots::default();
    let (id, active) = slots.issue(1);
    assert!(slots.want(1));
    slots.cancel_all();
    assert_ne!(active.load(Ordering::Relaxed), id);
    assert!(!slots.want(1));
}
