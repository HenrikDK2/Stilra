//! The bounded compositor readiness handoff.

use crate::common::Result;
use std::io::Read;
use std::os::unix::net::UnixStream;
use std::time::Instant;

/// The compositor emits this socket name once on successful initialization.
pub(super) fn ready(mut reader: UnixStream, deadline: Instant) -> Result<()> {
    for expected in b"wm-session\n" {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("wm readiness timed out".into());
        }

        reader
            .set_read_timeout(Some(remaining))
            .map_err(|e| format!("wm readiness: {e}"))?;
        let mut byte = [0];
        reader
            .read_exact(&mut byte)
            .map_err(|e| format!("wm readiness: {e}"))?;
        if byte[0] != *expected {
            return Err("wm returned an invalid readiness message".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod readiness_tests {
    use super::*;
    use std::io::Write;
    use std::time::Duration;

    #[test]
    fn an_open_silent_socket_has_a_readiness_deadline() {
        let (reader, _writer) = UnixStream::pair().unwrap();
        assert!(
            ready(reader, Instant::now())
                .unwrap_err()
                .contains("timed out")
        );
    }

    #[test]
    fn readiness_requires_the_complete_socket_name() {
        for (text, success) in [
            ("wm-session\n", true),
            ("other\n", false),
            ("wm-session", false),
        ] {
            let (reader, mut writer) = UnixStream::pair().unwrap();
            writer.write_all(text.as_bytes()).unwrap();
            drop(writer);
            assert_eq!(
                ready(reader, Instant::now() + Duration::from_secs(1)).is_ok(),
                success
            );
        }
    }
}
