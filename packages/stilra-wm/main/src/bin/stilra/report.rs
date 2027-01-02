//! `stilra report [--crash | --profile DIR]`: one issue-report zip in HOME.
//!
//! Plain: the compositor writes it (`issue-report`). `--crash` (run by `stilra-session`
//! after an abnormal exit) and `--profile DIR` (run by `stilra-profile`) write it here
//! with the same writer, facts taken from the compositor when it still answers.
use std::{
    env, fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, SystemTime},
};

use wm_session::report::{self, Kind, Request};

pub const USAGE: &str = "usage: stilra report [--crash | --profile DIR]";

fn directory(name: &str, fallback: &str) -> Option<PathBuf> {
    let absolute = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };

    absolute(name).or_else(|| absolute("HOME").map(|home| home.join(fallback)))
}

fn stamp() -> String {
    let now = stilra_time::LocalTime::now();
    format!(
        "{:04}-{:02}-{:02}-{:02}.{:02}",
        now.date.year, now.date.month, now.date.day, now.hour, now.minute
    )
}

fn notify(message: &str) {
    Command::new("notify-send")
        .args(["-a", "Stilra", "-t", "5000", "Report", message])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok();
}

/// Writes with the shared writer; `facts` are the compositor's, or the last it saved.
/// `now` is the report's instant: for a crash, when it was noticed.
fn write(
    kind: Kind,
    recording: Option<&Path>,
    facts: Option<String>,
    now: SystemTime,
) -> Result<PathBuf, crate::CliError> {
    let home = directory("HOME", "").ok_or(crate::CliError::Message("HOME is not set"))?;
    let logs = stilra_log::directory().ok_or(crate::CliError::Message("no log directory"))?;
    let config = directory("XDG_CONFIG_HOME", ".config")
        .ok_or(crate::CliError::Message("no config directory"))?;
    let live = facts.unwrap_or_else(|| {
        let saved = fs::read_to_string(logs.join("hdr-report.txt")).unwrap_or_default();
        format!("compositor unreachable; last saved hdr report follows\n{saved}")
    });

    report::write(&Request {
        kind,
        home: &home,
        logs: &logs,
        config: &config.join("stilra"),
        now,
        stamp: &stamp(),
        live: &live,
        recording,
    })
    .map_err(|source| crate::CliError::Io(None, source))
}

/// One crash report per burst: later crashes inside the debounce join the first.
fn debounced(logs: &Path) -> bool {
    let marker = logs.join(".crash-bundle.stamp");
    let window = Duration::from_secs(
        env::var("STILRA_CRASH_DEBOUNCE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(60),
    );
    let recent = fs::metadata(&marker)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.elapsed().ok())
        .is_some_and(|age| age < window);

    if !recent {
        fs::create_dir_all(logs).ok();
        fs::write(&marker, b"").ok();
    }

    recent
}

pub(crate) fn run(
    args: &[String],
    request: fn(&str) -> Result<String, String>,
) -> Result<(), crate::CliError> {
    match args {
        [] => {
            let path = match request("issue-report") {
                Ok(path) => PathBuf::from(path),
                Err(error) => {
                    eprintln!(
                        "stilra: compositor did not write the report ({error}); writing without it"
                    );
                    write(Kind::Manual, None, None, SystemTime::now())?
                }
            };

            println!("{}", path.display());
            Ok(())
        }
        [flag] if flag == "--crash" => {
            // The report belongs to a user's own session: never as root.
            if fs::metadata("/proc/self").is_ok_and(|meta| meta.uid() == 0) {
                return Ok(());
            }

            if stilra_log::directory().is_some_and(|logs| debounced(&logs)) {
                return Ok(());
            }

            let crashed = SystemTime::now();
            // Let the rest of a crash burst reach the logs first.
            let settle = env::var("STILRA_CRASH_SETTLE")
                .ok()
                .and_then(|v| v.parse().ok());
            std::thread::sleep(Duration::from_secs(settle.unwrap_or(30)));
            let path = write(Kind::Crash, None, request("issue-facts").ok(), crashed)?;
            println!("{}", path.display());
            notify(&format!("Crash report saved: {}", path.display()));
            Ok(())
        }
        [flag, dir] if flag == "--profile" => {
            let path = write(
                Kind::Profile,
                Some(Path::new(dir)),
                request("issue-facts").ok(),
                SystemTime::now(),
            )?;
            println!("{}", path.display());
            notify(&format!("Profile zip: {}", path.display()));
            Ok(())
        }
        _ => Err(crate::CliError::Message(USAGE)),
    }
}
