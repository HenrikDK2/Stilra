//! Log selection for a report (current session, deduplicated) and the 7-day retention.
use std::{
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

/// Ignore only the two timestamps. The PID and unexported fields distinguish events.
fn content(row: &str) -> &str {
    let Some((_, rest)) = row.split_once(" mono_ns=") else {
        return row;
    };
    rest.split_once(' ')
        .filter(|(mono, body)| mono.parse::<u64>().is_ok() && body.starts_with("pid="))
        .map_or(row, |(_, body)| body)
}

/// The readable tails of a log and its two rotations, in the order given.
fn tails<'a>(dir: &'a Path, names: [&'a str; 3]) -> impl Iterator<Item = String> + 'a {
    names
        .into_iter()
        .filter_map(|name| tail(&dir.join(name)).ok())
}

/// Half-open wall-time range of the session containing the report instant.
pub(super) fn session(dir: &Path, now: Duration) -> Range<Duration> {
    let mut newest = None;
    let mut end = Duration::MAX;

    let names = [
        "stilra-session.log.2",
        "stilra-session.log.1",
        "stilra-session.log",
    ];
    for text in tails(dir, names) {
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

    for text in tails(dir, ["wm.log.2", "wm.log.1", "wm.log"]) {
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

/// Compare adjacent source records before projection. Only the projection and
/// a repeat count are written. No table of private keys or second log copy.
pub(super) fn session_rows(
    text: &str,
    window: &Range<Duration>,
    mut project: impl FnMut(&mut String, &str, Option<Duration>),
) -> String {
    let mut out = String::new();
    let mut rows = text.lines().peekable();
    let mut inside = false;
    while let Some(row) = rows.next() {
        let stamp = wall(row);
        if let Some(at) = stamp {
            inside = window.contains(&at);
        }
        if !inside {
            continue;
        }
        let start = out.len();
        project(&mut out, row, stamp);
        if out.len() == start || stamp.is_none() {
            continue;
        }
        let key = content(row);
        let mut repeats = 0usize;
        while rows
            .next_if(|next| {
                wall(next).is_some_and(|at| window.contains(&at)) && content(next) == key
            })
            .is_some()
        {
            repeats += 1;
        }
        if repeats > 0 {
            _ = writeln!(out, "# {repeats} identical rows dropped");
        }
        // A short malformed input row may expand in projection. Evict in
        // chunks to avoid shifting the whole buffer on every append.
        if out.len() > FILE_CAP as usize {
            let cut = FILE_CAP as usize / 4;
            if let Some(end) = out.as_bytes()[cut..]
                .windows(6)
                .position(|bytes| bytes == b"\nwall=")
            {
                out.replace_range(..=cut + end, "# Older rows omitted\n");
            }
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

        let Ok(raw) = tail(&path) else {
            continue;
        };

        let mut text = super::closed::export_rows(&raw, window);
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
        let kept = session_rows(
            text,
            &(Duration::from_secs(100)..Duration::MAX),
            |out, row, _| {
                _ = writeln!(out, "{row}");
            },
        );
        assert!(!kept.contains("msg=old"));
        assert_eq!(
            kept.lines().filter(|row| row.starts_with("wall=")).count(),
            1
        );
        assert!(kept.contains("# 2 identical rows dropped"));
        assert!(kept.contains("continuation"));
    }
}
