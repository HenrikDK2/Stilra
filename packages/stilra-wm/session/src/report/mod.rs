//! The one issue-report writer: `stilra-report-YYYY-MM-DD-HH.MM.zip` in HOME.
//!
//! Hotkey, `stilra report`, the crash path and the profiler's zip all end in [`write`];
//! only what they add differs (`Kind`). Shared by the compositor
//! and the `stilra` and `stilra-session` binaries.
//!
//! Content: the current session's logs (deduplicated), system and compositor facts, the
//! config. Never: screenshots, traces, prompts, clipboard, keys, tokens, older logs.

mod closed;
mod export;
mod facts;
pub mod logs;
mod zip;

#[cfg(feature = "testing")]
pub use zip::read_all as read_test_archive;

use std::{
    fs,
    io::{self, BufWriter},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Manual,
    Crash,
    /// Adds the profiler's recording directory under `recording/`.
    Profile,
}

pub struct Request<'a> {
    pub kind: Kind,
    pub home: &'a Path,
    pub logs: &'a Path,
    /// `$XDG_CONFIG_HOME/stilra`.
    pub config: &'a Path,
    /// The report's instant; for a crash report the crash, not when it is written.
    pub now: SystemTime,
    /// `2026-12-10-14.32`, local time.
    pub stamp: &'a str,
    /// What the compositor knows: monitors, renderer, HDR.
    pub live: &'a str,
    pub recording: Option<&'a Path>,
}

/// Names that never enter a report, wherever they are found.
const SECRET_WORDS: &[&str] = &[
    "key",
    "token",
    "secret",
    "password",
    "passwd",
    "credential",
    "clipboard",
    "pem",
    "shadow",
    "cookie",
    "prompt",
];

fn secret(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SECRET_WORDS.iter().any(|word| lower.contains(word))
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

fn text(request: &Request) -> String {
    let kind = match request.kind {
        Kind::Manual => "manual",
        Kind::Crash => "crash",
        Kind::Profile => "profile",
    };

    let mut out = format!(
        "stilra issue report\nkind: {kind}\ntime: {}\nbuild: {}\n\n\
         == system\n{}\n== compositor\n{}\n",
        request.stamp,
        export::build(&logs::build(request.logs, seconds(request.now))),
        facts::system(),
        export::live(request.live).trim_end(),
    );
    out.push('\n');

    out
}

fn recording(dir: &Path, prefix: &str, files: &mut Vec<(String, PathBuf)>) {
    let Ok(read) = fs::read_dir(dir) else {
        return;
    };

    let mut entries: Vec<_> = read.flatten().collect();
    entries.sort_by_cached_key(fs::DirEntry::file_name);

    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(kind) = entry.file_type() else {
            continue;
        };

        if kind.is_symlink() || secret(&name) {
            continue;
        }

        let path = entry.path();

        if kind.is_dir() && prefix == "recording/" && name == "session-segments" {
            recording(&path, "recording/session-segments/", files);
        } else if kind.is_file() && export::attachment(&name, prefix != "recording/") {
            files.push((format!("{prefix}{name}"), path));
        }
    }
}

fn publish(temporary: &Path, home: &Path, stamp: &str) -> io::Result<PathBuf> {
    for attempt in 1..100 {
        let name = if attempt == 1 {
            format!("stilra-report-{stamp}.zip")
        } else {
            format!("stilra-report-{stamp}-{attempt}.zip")
        };

        let path = home.join(name);
        match stilra_sys::rename::exclusive(temporary, &path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }

    Err(io::Error::other("too many reports in one minute"))
}

/// Writes the report atomically (private file, renamed when complete) and returns its path.
pub fn write(request: &Request) -> io::Result<PathBuf> {
    let base = request.home.join("stilra-report");
    stilra_os::AtomicWrite::private(base).publish(
        |file| {
            let mut zip = zip::Zip::new(BufWriter::new(file));
            zip.add_bytes("report.txt", text(request).as_bytes())?;
            let since = logs::session_start(request.logs, seconds(request.now));

            for (name, body) in logs::session_logs(request.logs, since) {
                if !secret(&name) {
                    zip.add_bytes(&name, body.as_bytes())?;
                }
            }

            for name in ["config", "config.managed", "config.local"] {
                if let Some(body) = export::config(&request.config.join(name)) {
                    zip.add_bytes(&format!("config/{name}"), body.as_bytes())?;
                }
            }

            if let (Kind::Profile, Some(dir)) = (request.kind, request.recording) {
                let mut files = Vec::new();
                recording(dir, "recording/", &mut files);

                for (name, path) in files {
                    zip.add_file(&name, &path)?;
                }
            }

            zip.finish()?
                .into_inner()
                .map_err(io::IntoInnerError::into_error)?;
            Ok(())
        },
        |temporary, _| publish(temporary, request.home, request.stamp),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    pub(super) fn scratch(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("stilra-report-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("logs/apps")).unwrap();
        fs::create_dir_all(root.join("home")).unwrap();
        fs::create_dir_all(root.join("config")).unwrap();

        root
    }

    fn members(path: &Path) -> Vec<String> {
        zip::read_all(&fs::read(path).unwrap())
            .into_iter()
            .map(|(name, _)| name)
            .collect()
    }

    #[test]
    fn repetitive_profile_is_compressed_and_round_trips() {
        let root = scratch("compression");
        let frames = b"{\"frame\":12345}\n".repeat(65536);
        let recording = root.join("rec");
        fs::create_dir(&recording).unwrap();
        fs::write(recording.join("frames.jsonl"), &frames).unwrap();
        fs::write(recording.join("capture.json"), []).unwrap();
        let path = write(&Request {
            kind: Kind::Profile,
            home: &root.join("home"),
            logs: &root.join("logs"),
            config: &root.join("config"),
            now: UNIX_EPOCH,
            stamp: "compressed",
            live: "",
            recording: Some(&recording),
        })
        .unwrap();
        let archive = fs::read(path).unwrap();
        assert!(
            archive.len() < frames.len() / 4,
            "zip size {}",
            archive.len()
        );
        let members = zip::read_all(&archive);
        assert!(members.contains(&("recording/frames.jsonl".into(), frames)));
        assert!(members.contains(&("recording/capture.json".into(), Vec::new())));
        fs::remove_dir_all(root).unwrap();
    }

    /// Only session logs, config and facts enter; app output and secret-named files stay out.
    #[test]
    fn report_holds_the_session_and_no_secret_bearing_file() {
        let root = scratch("content");
        let logs = root.join("logs");
        fs::write(
            logs.join("stilra-session.log"),
            "wall=50 mono_ns=0 pid=1 level=Info component=stilra-session category=startup \
             msg=starting\n",
        )
        .unwrap();
        fs::write(
            logs.join("wm.log"),
            "wall=60 mono_ns=0 pid=2 level=Warn msg=slow\n",
        )
        .unwrap();
        fs::write(logs.join("apps/term.log"), "password: hunter2\n").unwrap();
        fs::write(root.join("config/config"), "terminal = foot\n").unwrap();
        fs::write(root.join("config/api-token"), "x").unwrap();
        let recording = root.join("rec");
        fs::create_dir_all(&recording).unwrap();
        fs::write(recording.join("frames.jsonl"), "{}").unwrap();
        fs::write(recording.join("clipboard.txt"), "secret").unwrap();
        fs::write(recording.join("ssh.key"), "secret").unwrap();

        let request = Request {
            kind: Kind::Profile,
            home: &root.join("home"),
            logs: &logs,
            config: &root.join("config"),
            now: UNIX_EPOCH + Duration::from_secs(100),
            stamp: "2026-12-10-14.32",
            live: "monitors: DP-1 3840x2160",
            recording: Some(&recording),
        };

        let path = write(&request).unwrap();
        assert_eq!(
            path.file_name().unwrap(),
            "stilra-report-2026-12-10-14.32.zip"
        );
        let mut names = members(&path);
        names.sort();
        assert_eq!(
            names,
            [
                "config/config",
                "logs/stilra-session.log",
                "logs/wm.log",
                "recording/frames.jsonl",
                "report.txt"
            ]
        );

        let second = write(&request).unwrap();
        assert_eq!(
            second.file_name().unwrap(),
            "stilra-report-2026-12-10-14.32-2.zip"
        );
    }

    /// An 8-day-old log is removed and a 6-day-old one kept, against a frozen clock.
    #[test]
    fn logs_older_than_seven_days_are_removed() {
        let root = scratch("retention");
        let logs = root.join("logs");
        let now = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let aged = |name: &str, days: u64| {
            let path = logs.join(name);
            fs::write(&path, "x").unwrap();
            fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(now - Duration::from_secs(days * 86400))
                .unwrap();
        };

        aged("wm.log.1", 8);
        aged("apps/old.log", 8);
        aged("wm.log", 6);
        aged("crash-wm-1-2.log", 6);
        aged("notes.txt", 30);

        assert_eq!(logs::prune(&logs, now), 2);
        assert!(!logs.join("wm.log.1").exists() && !logs.join("apps/old.log").exists());
        assert!(logs.join("wm.log").exists() && logs.join("crash-wm-1-2.log").exists());
        assert!(logs.join("notes.txt").exists(), "only logs are pruned");
    }

    /// A session started while a crash report settles does not replace the crashed one.
    #[test]
    fn crash_report_covers_the_session_that_crashed() {
        let root = scratch("crashed-session");
        let logs = root.join("logs");
        fs::create_dir_all(&logs).unwrap();
        let start = |wall: u64, commit: &str| {
            format!(
                "wall={wall}.5 mono_ns=0 pid=1 level=Info component=stilra-session \
                 category=startup version=\"0.1.0\" commit=\"{commit}\" msg=starting\n"
            )
        };

        fs::write(logs.join("stilra-session.log.1"), start(100, "old")).unwrap();
        fs::write(logs.join("stilra-session.log"), start(200, "new")).unwrap();
        fs::write(logs.join("wm.log.1"), start(101, "old")).unwrap();
        fs::write(logs.join("wm.log"), start(201, "new")).unwrap();

        assert_eq!(logs::session_start(&logs, 150), 100);
        assert_eq!(logs::session_start(&logs, 250), 200);
        assert!(logs::build(&logs, 150).contains("\"old\""));
        assert!(logs::build(&logs, 250).contains("\"new\""));
    }
}

#[cfg(test)]
mod publication_tests;

#[cfg(test)]
mod privacy_tests;
