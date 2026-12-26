//! Commands scoped to the recording the collector started.
use std::io;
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

pub(super) fn timed_command(
    command: &str,
    active: bool,
    started: u64,
) -> io::Result<Option<&'static str>> {
    if command == "timed-start" {
        return Ok((!active).then_some("start"));
    }
    if active && command == format!("timed-stop {} {started}", std::process::id()) {
        return Ok(Some("stop"));
    }
    Err(io::Error::other("recording changed before timed stop"))
}
