//! Log selection for a report (current session, deduplicated) and the 7-day retention.
use std::{
    collections::HashMap,
    fmt::Write as _,
    fs,
    io::{self, Read, Seek, SeekFrom},
    ops::Range,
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

pub(super) fn wall(row: &str) -> Option<Duration> {
    let stamp = row.strip_prefix("wall=")?.split_ascii_whitespace().next()?;
    let (seconds, fraction) = stamp.split_once('.').unwrap_or((stamp, ""));
    if fraction.len() > 9 || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let nanos = fraction.parse::<u32>().unwrap_or(0) * 10u32.pow(9 - fraction.len() as u32);
    Some(Duration::new(seconds.parse().ok()?, nanos))
}

/// Everything after the three per-row stamps (`wall= mono_ns= pid=`).
fn content(row: &str) -> &str {
    row.splitn(4, ' ').nth(3).unwrap_or(row)
}

/// Half-open wall-time range of the session containing the report instant.
pub(super) fn session(dir: &Path, now: Duration) -> Range<Duration> {
    let mut newest = None;
    let mut end = Duration::MAX;

    for name in [
        "stilra-session.log.2",
        "stilra-session.log.1",
        "stilra-session.log",
    ] {
        let Ok(text) = tail(&dir.join(name)) else {
            continue;
        };

        for row in text.lines() {
            if row.contains("component=stilra-session")
                && row.ends_with("msg=starting")
                && let Some(start) = wall(row)
            {
                if start <= now {
                    newest = newest.max(Some(start));
                } else {
                    end = end.min(start);
                }
            }
        }
    }

    newest.unwrap_or_else(|| now.saturating_sub(Duration::from_secs(FALLBACK_WINDOW)))..end
}

/// `version=… commit=…` of the newest compositor start at or before `now`.
pub(super) fn build(dir: &Path, now: Duration) -> String {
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
        let stamped = wall(row).map(|stamp| stamp.as_secs());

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

/// `(archive name, text)` for the session's logs. Crash logs are included when written
/// during the session; per-app output is not (it can carry anything a program prints).
pub(super) fn session_logs(dir: &Path, window: &Range<Duration>) -> Vec<(String, String)> {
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

        if modified < window.start.as_secs() {
            continue;
        }

        // Crash names include the write time in nanoseconds. The ring
        // buffer in a later crash can still include older rows.
        if name.starts_with("crash-")
            && let Some(at) = name
                .rsplit('-')
                .nth(1)
                .and_then(|value| value.parse().ok())
                .map(Duration::from_nanos)
            && !window.contains(&at)
        {
            continue;
        }
        let Ok(text) = tail(&path) else {
            continue;
        };

        let raw = text;
        let mut text = session_rows(
            &super::closed::export_rows(&raw, window),
            window.start.as_secs(),
        );
        if name.starts_with("crash-") {
            text.push_str(&super::closed::crash_location(&raw));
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
}
