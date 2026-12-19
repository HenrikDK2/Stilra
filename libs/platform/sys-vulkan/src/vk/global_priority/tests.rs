use super::*;

/// `VK_ERROR_NOT_PERMITTED_KHR`.
const NOT_PERMITTED: i32 = -1_000_174_001;

#[test]
fn denied_priority_falls_back_to_the_default_queue() {
    let mut chains = Vec::new();
    let (result, outcome) = create(None, |chain| {
        chains.push(chain.map(|info| info.global_priority));
        if chain.is_some() { NOT_PERMITTED } else { 0 }
    });

    assert_eq!(result, 0);
    assert_eq!(outcome, Outcome::Denied(NOT_PERMITTED));
    assert_eq!(chains, [Some(1024), Some(512), None]);
}

#[test]
fn realtime_denied_falls_back_to_high_priority() {
    let mut chains = Vec::new();
    let (result, outcome) = create(None, |chain| {
        let priority = chain.map(|info| info.global_priority);
        chains.push(priority);
        match priority {
            Some(1024) => NOT_PERMITTED,
            Some(512) => 0,
            _ => panic!("should stop once HIGH succeeds"),
        }
    });

    assert_eq!(result, 0);
    assert_eq!(outcome, Outcome::Granted);
    assert_eq!(chains, [Some(1024), Some(512)]);
}

#[test]
fn granted_priority_creates_the_device_once() {
    let mut chains = Vec::new();
    let (result, outcome) = create(None, |chain| {
        chains.push(chain.map(|info| info.global_priority));
        0
    });

    assert_eq!((result, outcome), (0, Outcome::Granted));
    assert_eq!(chains, [Some(1024)]);
}

#[test]
fn skipped_request_never_chains_a_priority() {
    let (result, outcome) = create(Some(Outcome::Unsupported), |chain| {
        assert!(chain.is_none());
        0
    });

    assert_eq!((result, outcome), (0, Outcome::Unsupported));
}

#[test]
fn without_the_capability_the_default_queue_is_used_unrequested() {
    // A wm started without the wrapper: no request, the device still opens.
    let skipped = decide(true, true, Nice::Missing);
    let (result, outcome) = create(skipped, |chain| {
        assert!(chain.is_none());
        0
    });

    assert_eq!((result, outcome), (0, Outcome::Missing));
    assert!(outcome.fell_back());
}

#[test]
fn recreated_device_after_the_drop_falls_back() {
    assert_eq!(decide(true, true, Nice::Dropped), Some(Outcome::Dropped));
    assert_eq!(decide(true, true, Nice::Held), None);
    assert_eq!(decide(true, false, Nice::Held), Some(Outcome::Off));
    assert_eq!(decide(false, true, Nice::Held), Some(Outcome::Unsupported));
    assert!(!Outcome::Off.fell_back() && !Outcome::Granted.fell_back());
}

#[test]
fn unrelated_failure_still_reports_the_second_result() {
    let (result, outcome) = create(None, |_| -3);

    assert_eq!((result, outcome), (-3, Outcome::Denied(-3)));
}
