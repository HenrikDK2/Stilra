//! Commands scoped to the recording the collector started.
use std::io;
pub fn timed_command(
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

#[cfg(test)]
mod tests;
