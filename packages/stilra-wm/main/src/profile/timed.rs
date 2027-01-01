//! Lives in `wm_profile_glue`.

pub(crate) use wm_profile_glue::timed::timed_command;

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn timed_stop_only_owns_its_recording() {
    assert!(timed_command("timed-start", true, 1).unwrap().is_none());
    assert_eq!(
        timed_command("timed-start", false, 1).unwrap(),
        Some("start")
    );
    let stop = format!("timed-stop {} 55", std::process::id());
    assert_eq!(timed_command(&stop, true, 55).unwrap(), Some("stop"));
    assert!(timed_command(&stop, true, 56).is_err());
}
