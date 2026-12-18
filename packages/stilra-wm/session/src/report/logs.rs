//! Log selection for a report (current session, deduplicated) and the 7-day retention.
use std::{
    collections::HashMap,
    fmt::Write as _,
    fs,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// Logs older than this are deleted at session start and never enter a report.
pub const RETENTION: Duration = Duration::from_secs(7 * 24 * 3600);
/// Per file; the newest rows win. Keeps a report small enough to mail.
const FILE_CAP: u64 = 4 << 20;
/// Without a session start marker the report covers this much.
const FALLBACK_WINDOW: u64 = 3600;

fn is_log(name: &str) -> bool {
    name.ends_with(".log") || name.ends_with(".log.1") || name.ends_with(".log.2")
}

fn wall(row: &str) -> Option<u64> {
    let value = row.strip_prefix("wall=")?.split([' ', '.']).next()?;
    value.parse().ok()
}

/// Everything after the three per-row stamps (`wall= mono_ns= pid=`).
fn content(row: &str) -> &str {
    row.splitn(4, ' ').nth(3).unwrap_or(row)
}

/// Wall second of the newest `stilra-session` start at or before `now`: the report
/// covers this session. A crash report passes the crash instant, so a session started
/// while the report settles does not hide the session that crashed.
pub fn session_start(dir: &Path, now: u64) -> u64 {
    let mut newest = None;

    for name in [
        "stilra-session.log.2",
        "stilra-session.log.1",
        "stilra-session.log",
    ] {
        let Ok(text) = tail(&dir.join(name)) else {
            continue;
        };

        for row in text.lines() {
            if row.contains("component=stilra-session") && row.ends_with("msg=starting") {
                newest = wall(row).filter(|&start| start <= now).or(newest);
            }
        }
    }

    newest.unwrap_or_else(|| now.saturating_sub(FALLBACK_WINDOW))
}

/// `version=… commit=…` of the newest compositor start at or before `now`.
pub fn build(dir: &Path, now: u64) -> String {
    let mut found = String::from("unknown");

    for name in ["wm.log.2", "wm.log.1", "wm.log"] {
        let Ok(text) = tail(&dir.join(name)) else {
            continue;
        };

        let started = |row: &&str| {
            row.ends_with("msg=starting") && wall(row).is_none_or(|start| start <= now)
        };

        for row in text.lines().filter(started) {
            let pick = |key: &str| row.split(' ').find(|word| word.starts_with(key));

            if let (Some(version), Some(commit)) = (pick("version="), pick("commit=")) {
                found = format!("{version} {commit}");
            }
        }
    }

    found
}

fn tail(path: &Path) -> io::Result<String> {
    let mut file = stilra_sys::fs::open_regular(path)?;
    let length = file.metadata()?.len();

    if length > FILE_CAP {
        file.seek(SeekFrom::Start(length - FILE_CAP))?;
    }

    let mut bytes = Vec::new();
    file.take(FILE_CAP).read_to_end(&mut bytes)?;
    let text = String::from_utf8(bytes)
        .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned());

    // A cut file starts mid-row.
    Ok(if length > FILE_CAP {
        text.split_once('\n')
            .map_or_else(String::new, |(_, rest)| rest.to_owned())
    } else {
        text
    })
}

/// Rows of one file at or after `since`, identical records (same text, only stamps differ)
/// kept once with a closing count. Rows without a stamp follow their predecessor.
pub fn session_rows(text: &str, since: u64) -> String {
    let mut out = String::new();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    let mut order = Vec::new();
    let mut inside = false;

    for row in text.lines() {
        let stamped = wall(row);

        if let Some(at) = stamped {
            inside = at >= since;
        }

        if !inside {
            continue;
        }

        let key = if stamped.is_some() { content(row) } else { row };
        let count = seen.entry(key).or_insert(0);
        *count += 1;

        if *count == 1 {
            out.push_str(row);
            out.push('\n');
            order.push(key);
        }
    }

    for key in order {
        let repeats = seen[key] - 1;

        if repeats > 0 {
            let _ = writeln!(out, "# {repeats} identical rows dropped: {key}");
        }
    }

    out
}

/// Components that write logs (process names, compile-time constants).
const COMPONENTS: &[&str] = &[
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
];
/// Static log categories (first argument of the log macros).
const CATEGORIES: &[&str] = &[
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
];
/// Closed reason codes: `std::io::ErrorKind` variant names.
const REASONS: &[&str] = &[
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
];
/// Static message templates (no interpolated values).
const MESSAGES: &[&str] = &[
    "starting",
    "stalled",
    "slow",
    "stopping",
    "exiting",
    "wm-portal start failed",
    "log queue full",
];

/// Value of `key=` among the structured fields, kept only when it is in `allowed`.
fn field<'a>(head: &'a str, key: &str, allowed: &[&str]) -> Option<&'a str> {
    head.split_ascii_whitespace()
        .find_map(|word| word.strip_prefix(key)?.strip_prefix('='))
        .filter(|value| allowed.contains(value))
}

/// Keep timing, severity and closed structured fields (component, category,
/// reason code, static message template) without exporting free text, other
/// field values or continuation lines. Deduplicate after this projection.
fn export_rows(text: &str, since: u64) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for row in text.lines() {
        let Some(at) = wall(row).filter(|at| *at >= since) else {
            continue;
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
        let message = message
            .filter(|msg| MESSAGES.contains(msg))
            .unwrap_or("omitted");
        let _ = write!(out, "wall={at} mono_ns={mono} pid={pid} level={level}");
        for (key, allowed) in [
            ("component", COMPONENTS),
            ("category", CATEGORIES),
            ("reason", REASONS),
        ] {
            if let Some(value) = field(head, key, allowed) {
                let _ = write!(out, " {key}={value}");
            }
        }
        let _ = writeln!(out, " msg={message}");
    }
    out
}

/// `(archive name, text)` for the session's logs. Crash logs are included when written
/// during the session; per-app output is not (it can carry anything a program prints).
pub fn session_logs(dir: &Path, since: u64) -> Vec<(String, String)> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut names: Vec<PathBuf> = read.filter_map(|entry| Some(entry.ok()?.path())).collect();
    names.sort_unstable();
    let mut logs = Vec::new();

    for path in names {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };

        if !super::export::log_name(name) {
            continue;
        }

        let modified = fs::metadata(&path)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |time| time.as_secs());

        if modified < since {
            continue;
        }

        let Ok(text) = tail(&path) else {
            continue;
        };

        let mut text = session_rows(&export_rows(&text, since), since);
        if name.starts_with("crash-") {
            text.push_str("# Crash details omitted\n");
        }

        if !text.is_empty() {
            logs.push((format!("logs/{name}"), text));
        }
    }

    logs
}

/// Deletes logs not written for [`RETENTION`] before `now`; returns how many went.
pub fn prune(dir: &Path, now: SystemTime) -> usize {
    let mut removed = 0;

    for folder in [dir.to_owned(), dir.join("apps")] {
        let Ok(read) = fs::read_dir(&folder) else {
            continue;
        };

        for entry in read.flatten() {
            let path = entry.path();
            let log = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(is_log);
            let old = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .is_ok_and(|time| now.duration_since(time).is_ok_and(|age| age > RETENTION));

            if log && old && path.is_file() && fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
    }

    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window opens at the session start and identical rows collapse.
    #[test]
    fn rows_before_the_session_go_and_repeats_collapse() {
        let text = "wall=10 mono_ns=1 pid=2 level=Info msg=old\n\
                    wall=100 mono_ns=1 pid=2 level=Warn msg=slow\n\
                    wall=101 mono_ns=2 pid=2 level=Warn msg=slow\n\
                    wall=102 mono_ns=3 pid=2 level=Warn msg=slow\n\
                    continuation\n";
        let kept = session_rows(text, 100);
        assert!(!kept.contains("msg=old"));
        assert_eq!(
            kept.lines().filter(|row| row.starts_with("wall=")).count(),
            1
        );
        assert!(kept.contains("# 2 identical rows dropped"));
        assert!(kept.contains("continuation"));
    }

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
        let out = export_rows(&text, 0);
        let first = out.lines().next().unwrap();
        assert_eq!(
            first,
            "wall=5 mono_ns=1 pid=2 level=Warn component=wm-portal category=app \
             reason=NotFound msg=wm-portal start failed"
        );
        assert!(out.contains("level=Warn category=app msg=omitted"));
        assert!(!out.contains("alice") && !out.contains("Secret") && !out.contains("title"));
    }
}
