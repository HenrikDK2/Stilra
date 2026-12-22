//! Closed-vocabulary projection of log rows for a report: no free text leaves the machine.
use super::{logs::session_rows, sign_in};
use std::{collections::HashSet, sync::LazyLock};

/// Components that write logs (process names, compile-time constants).
static COMPONENTS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    HashSet::from([
        "wm",
        "stilra-session",
        "files",
        "files-portal",
        "greeter-backdrop",
        "image-viewer",
        "launcher",
        "lock",
        "osd",
        "panel",
        "screenshot",
        "stilra-notify",
        "stilra-polkit",
        "task-manager",
        "wallpaper",
        "wm-portal",
    ])
});
/// Static log categories (first argument of the log macros).
static CATEGORIES: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    HashSet::from([
        "app",
        "config",
        "kms",
        "logind",
        "polkit",
        "auth",
        "startup",
        "renderer",
        "network",
        "keyring",
        "socket",
        "protocol",
        "shm",
        "security",
        "action",
        "zerotier",
        "test-control",
        "session",
        "privilege",
        "monitor",
        "launch",
        "hdr",
        "cleanup",
        "chooser",
        "xwayland",
        "surface",
        "output",
        "opt",
        "operation",
        "input",
        "icons",
        "font",
        "ctl",
        "client",
        "appimage",
        "logger",
        "frame",
    ])
});
/// Fixed errors logged by the WM for both protocol and SHM disconnects.
static SHM_ERRORS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    HashSet::from([
        "unreadable shm buffer",
        "need a square shm buffer",
        "invalid pool size",
        "pool fd must be a local file or memfd",
        "too many or too large pools",
        "cannot map pool",
        "invalid pool resize",
        "pool exceeds the mapping cap",
        "cannot grow pool",
        "unsupported format",
        "invalid buffer bounds",
        "too many buffers",
    ])
});
/// Closed reason codes: `std::io::ErrorKind` variant names.
static REASONS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    HashSet::from([
        "NotFound",
        "PermissionDenied",
        "ConnectionRefused",
        "ConnectionReset",
        "ConnectionAborted",
        "NotConnected",
        "AddrInUse",
        "AddrNotAvailable",
        "BrokenPipe",
        "AlreadyExists",
        "WouldBlock",
        "InvalidInput",
        "InvalidData",
        "TimedOut",
        "WriteZero",
        "Interrupted",
        "Unsupported",
        "UnexpectedEof",
        "OutOfMemory",
        "Other",
    ])
});
/// Static message templates (no interpolated values).
static MESSAGES: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    let mut messages = HashSet::from([
        "starting",
        "starting compositor",
        "panel configuration",
        "Wayland connection ready",
        "Wayland output mode",
        "Wayland session",
        "output configuration",
        "output ready",
        "client connected",
        "client disconnected",
        "client set app ID",
        "first commit",
        "first map",
        "first display commit",
        "greeter neutral scanout handed off",
        "greeter frame copied",
        "using page flips for callbacks without damage",
        "Invalid SHM buffer bounds",
        "stalled",
        "slow",
        "stopping",
        "exiting",
        "wm-portal start failed",
        "log queue full",
        "compose time exceeded refresh budget",
        "page flip rejected, repainting with a modeset",
        "wm-portal: CreateSession refused: duplicate session handle",
        "wm-portal: SelectSources refused: unknown session",
        "wm-portal: SelectSources refused: options not understood (types, cursor_mode or persist_mode)",
        "wm-portal: SelectSources refused: session already started",
        "wm-portal: Start refused: unknown session or sources not selected",
        "wm-portal: Start failed: the source picker could not open (no wm link or overlay)",
        "wm-portal: Start failed: the stream ended before it started (no producer, PipeWire or format failure)",
    ]);
    messages.extend(sign_in::ALL);
    messages
});

/// The source location a crash report heads with `crash_at=file:line`, kept only as a
/// relative workspace path; absolute paths (dependencies, store paths) name the machine.
pub(super) fn crash_location(text: &str) -> String {
    let at = text
        .lines()
        .find_map(|row| row.strip_prefix("crash_at="))
        .and_then(|at| {
            let (file, line) = at.rsplit_once(':')?;
            let safe = file.ends_with(".rs")
                && !file.starts_with('/')
                && !file.split('/').any(|part| part.is_empty() || part == "..")
                && file
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/'));
            (safe && !line.is_empty() && line.bytes().all(|b| b.is_ascii_digit())).then_some(at)
        });

    format!("# Crash at {}\n", at.unwrap_or("unknown"))
}

/// Value of `key=` among the structured fields, kept only when it is in `allowed`.
fn field<'a>(head: &'a str, key: &str, allowed: &HashSet<&str>) -> Option<&'a str> {
    head.split_ascii_whitespace()
        .find_map(|word| word.strip_prefix(key)?.strip_prefix('='))
        .filter(|value| allowed.contains(value))
}

const REDACTED: &str = "*REDACTED*";

mod classify;
#[cfg(test)]
mod events;

/// Keep timing, severity and closed structured fields (component, category,
/// reason code, static message template) without exporting free text, other
/// field values or continuation lines.
pub(super) fn export_rows(text: &str, window: &std::ops::Range<std::time::Duration>) -> String {
    use std::fmt::Write;
    session_rows(text, window, |out, row, stamp| {
        let Some(at) = stamp.map(|at| at.as_secs()) else {
            return;
        };
        let (head, message) = row
            .split_once(" msg=")
            .map_or((row, None), |(head, msg)| (head, Some(msg)));
        let mut words = head.split_ascii_whitespace();
        let _ = words.next();
        let number = |word: Option<&str>, key: &str| {
            word.and_then(|w| w.strip_prefix(key))
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or_default()
        };
        let mono = number(words.next(), "mono_ns=");
        let pid = number(words.next(), "pid=");
        let level = words
            .next()
            .and_then(|w| w.strip_prefix("level="))
            .filter(|level| matches!(*level, "Trace" | "Debug" | "Info" | "Warn" | "Error"))
            .unwrap_or("unknown");
        let _ = write!(out, "wall={at} mono_ns={mono} pid={pid} level={level}");
        let mut kept = 0;
        for (key, allowed) in [
            ("component", &*COMPONENTS),
            ("category", &*CATEGORIES),
            ("reason", &*REASONS),
        ] {
            if let Some(value) = field(head, key, allowed) {
                let _ = write!(out, " {key}={value}");
                kept += 1;
            }
        }
        if words.count() > kept && classify::disconnect(head, out).is_none() {
            let _ = write!(out, " fields={REDACTED}");
        }
        let message = classify::event(head, message.unwrap_or_default(), out);
        let _ = writeln!(out, " msg={message}");
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Closed fields survive the export; free text and unknown values do not.
    #[test]
    fn export_keeps_closed_fields_and_drops_free_text() {
        let secret = "/home/alice/Secret Window";
        let text = format!(
            "wall=5 mono_ns=1 pid=2 level=Warn component=wm-portal category=app \
             reason=NotFound msg=wm-portal start failed\n\
             wall=6 mono_ns=2 pid=2 level=Warn component={secret} category=app \
             reason={secret} title={secret} msg=open {secret} failed\n"
        );
        let out = export_rows(
            &text,
            &(std::time::Duration::ZERO..std::time::Duration::MAX),
        );
        let first = out.lines().next().unwrap();
        assert_eq!(
            first,
            "wall=5 mono_ns=1 pid=2 level=Warn component=wm-portal category=app \
             reason=NotFound msg=wm-portal start failed"
        );
        assert!(out.contains("level=Warn category=app fields=*REDACTED* msg=*REDACTED*"));
        assert!(!out.contains("alice") && !out.contains("Secret") && !out.contains("title"));
    }

    /// Only a relative source location survives from a crash report's head.
    #[test]
    fn crash_location_keeps_only_relative_source_paths() {
        let at = |text: &str| crash_location(text);
        assert_eq!(
            at("crash_at=packages/stilra-wm/main/src/run.rs:42\npanicked at /home/alice/x"),
            "# Crash at packages/stilra-wm/main/src/run.rs:42\n"
        );
        for bad in [
            "crash_at=/home/alice/.cargo/registry/src/x.rs:1",
            "crash_at=../alice/x.rs:1",
            "crash_at=src/Secret Window.rs:1",
            "crash_at=src/x.rs:1 alice",
            "no head at all",
        ] {
            assert_eq!(at(bad), "# Crash at unknown\n", "{bad}");
        }
    }

    /// The ScreenCast and frame warns keep their static message; interpolated free text is dropped.
    #[test]
    fn export_keeps_screencast_and_frame_warns() {
        let text = "wall=5 mono_ns=1 pid=2 level=Warn component=wm-portal category=app \
             msg=wm-portal: Start failed: the stream ended before it started (no producer, PipeWire or format failure)\n\
             wall=6 mono_ns=2 pid=2 level=Warn component=wm category=frame slow_frames=3 \
             msg=compose time exceeded refresh budget\n\
             wall=7 mono_ns=3 pid=2 level=Warn component=wm-portal category=app \
             msg=wm-portal: screenshot not saved: /home/alice/Secret.png\n";
        let out = export_rows(text, &(std::time::Duration::ZERO..std::time::Duration::MAX));
        assert!(out.contains(
            "component=wm-portal category=app msg=wm-portal: Start failed: the stream ended"
        ));
        assert!(out.contains(
            "component=wm category=frame fields=*REDACTED* msg=compose time exceeded refresh budget"
        ));
        assert!(!out.contains("alice") && !out.contains("slow_frames"));
        assert_eq!(out.matches("msg=*REDACTED*").count(), 1);
    }
}
