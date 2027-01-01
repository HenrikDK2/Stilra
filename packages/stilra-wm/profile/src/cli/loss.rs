//! A finished capture that lost trace events says so on stderr, with the way to keep the window.

use std::fs;
use std::path::Path;

fn counts(text: &str) -> Result<(u64, u64), String> {
    let row = crate::json::parse(text.as_bytes()).map_err(|error| error.to_string())?;
    if row.as_dict().is_none() {
        return Err("expected session object".into());
    }

    let count = |field: &str| {
        if row.has(field) {
            match row[field] {
                crate::json::Value::Int(number) => u64::try_from(number).ok(),
                crate::json::Value::Big(number) => u64::try_from(number).ok(),
                _ => None,
            }
            .ok_or_else(|| format!("invalid {field}"))
        } else {
            Ok(0)
        }
    };
    Ok((count("overwritten_events")?, count("dropped_events")?))
}

/// A capture warning for the two independent loss counters.
pub fn warning(directory: &Path) -> Option<String> {
    let text = match fs::read_to_string(directory.join("session.json")) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => return Some(format!("warning: cannot read session loss: {e}")),
    };
    let (lost, dropped) = match counts(&text) {
        Ok(counts) => counts,
        Err(error) => return Some(format!("warning: invalid session loss: {error}")),
    };
    if dropped > 0 {
        return Some(format!(
            "warning: compositor dropped {dropped} trace events and overwrote {lost} trace events. Check retained session segments for coverage."
        ));
    }

    (lost != 0).then(|| {
        format!(
            "warning: the compositor ring overwrote {lost} trace events, check retained segments for the \
             start of the capture; start the session with STILRA_PROFILE=1 (spills the whole \
             window to disk) or raise STILRA_PROFILE_RING_MIB (at most 256)"
        )
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::{counts, warning};
    fn overwritten(text: &str) -> u64 {
        counts(text).unwrap().0
    }

    #[test]
    fn counts_come_from_session_json() {
        assert!(counts(r#"{"dropped_events":false}"#).is_err());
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
        std::fs::write(directory.join("session.json"), r#"{"dropped_events":7}"#).unwrap();
        assert!(warning(&directory).unwrap().contains("dropped 7"));
        std::fs::remove_dir_all(&directory).unwrap();
    }
}
