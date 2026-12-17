//! A finished capture that lost trace events says so on stderr, with the way to keep the window.

use std::fs;
use std::path::Path;

/// `overwritten_events` of a `session.json` text: events the compositor ring replaced.
fn overwritten(text: &str) -> u64 {
    let Some((_, rest)) = text.split_once("\"overwritten_events\":") else {
        return 0;
    };
    let digits: String = rest
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();

    digits.parse().unwrap_or(0)
}

/// The warning for a capture directory, `None` when nothing was overwritten.
pub fn warning(directory: &Path) -> Option<String> {
    let text = fs::read_to_string(directory.join("session.json")).ok()?;
    let lost = overwritten(&text);

    (lost != 0).then(|| {
        format!(
            "warning: the compositor ring overwrote {lost} trace events, so the start of the \
             capture is missing; start the session with STILRA_PROFILE=1 (spills the whole \
             window to disk) or raise STILRA_PROFILE_RING_MIB (at most 256)"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::{overwritten, warning};

    #[test]
    fn counts_come_from_session_json() {
        assert_eq!(
            overwritten(r#"{"version":1,"dropped_events":0,"overwritten_events":1048577,"x":1}"#),
            1_048_577
        );
        assert_eq!(overwritten(r#"{"overwritten_events": 0}"#), 0);
        assert_eq!(overwritten("{}"), 0);
    }

    #[test]
    fn only_lossy_captures_warn() {
        let directory = std::env::temp_dir().join(format!("loss-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        assert_eq!(warning(&directory), None);
        std::fs::write(
            directory.join("session.json"),
            r#"{"overwritten_events":5}"#,
        )
        .unwrap();
        assert!(warning(&directory).unwrap().contains("overwrote 5 trace"));
        std::fs::write(
            directory.join("session.json"),
            r#"{"overwritten_events":0}"#,
        )
        .unwrap();
        assert_eq!(warning(&directory), None);
        std::fs::remove_dir_all(&directory).unwrap();
    }
}
