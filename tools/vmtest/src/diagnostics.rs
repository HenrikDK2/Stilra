//! Failure-only VM session evidence; successful journal waits collect nothing.

use crate::jsonout::Value;
use crate::proc::{capture, strerror};
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use stilra_tool_common::shlex::quote;

pub const COMMAND_BYTES: usize = 32768;
pub const EXCERPT_CHARS: usize = 8192;
pub const MAX_PROCESSES: usize = 4;
pub const MAX_THREADS: usize = 16;
pub const MAX_CONNECTORS: usize = 16;

/// Capture steps of one collection; tests replace them.
pub use crate::procstate::{drm_state, process_state, read_field};

pub struct Capture<'a> {
    pub processes: &'a dyn Fn() -> Result<Value, String>,
    pub drm: &'a dyn Fn() -> Result<Value, String>,
    pub command: &'a dyn Fn(&[String]) -> Value,
}

/// Run one collector command through a bounded pipeline; never longer than five seconds.
pub fn run_command(arguments: &[String]) -> Value {
    run_within(arguments, "3s")
}

/// [`run_command`] with the limit `timeout` gets, below five seconds.
pub fn run_within(arguments: &[String], limit: &str) -> Value {
    let words: Vec<String> = arguments.iter().map(|word| quote(word)).collect();
    let pipeline = format!(
        "{} 2>&1 | stdbuf -o0 head -c {COMMAND_BYTES}",
        words.join(" ")
    );
    let mut command = Command::new("timeout");
    command.args([
        "--kill-after=1s",
        limit,
        "bash",
        "-o",
        "pipefail",
        "-c",
        &pipeline,
    ]);

    match capture(command, Duration::from_secs(5)) {
        Err(error) => Value::obj([("error", strerror(&error).into())]),
        Ok(done) if done.timed_out => Value::obj([
            ("error", "collector command exceeded five seconds".into()),
            (
                "text",
                String::from_utf8_lossy(&done.bytes[..done.bytes.len().min(COMMAND_BYTES)])
                    .into_owned()
                    .into(),
            ),
        ]),
        Ok(done) => Value::obj([
            ("status", i64::from(done.status.unwrap_or(-1)).into()),
            (
                "text",
                String::from_utf8_lossy(&done.bytes[..done.bytes.len().min(COMMAND_BYTES)])
                    .into_owned()
                    .into(),
            ),
            ("truncated", (done.bytes.len() >= COMMAND_BYTES).into()),
        ]),
    }
}

fn save(path: &Path, snapshot: &Value) -> io::Result<()> {
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, snapshot.pretty() + "\n")?;
    fs::set_permissions(&temporary, fs::Permissions::from_mode(0o644))?;

    fs::rename(&temporary, path)
}

fn collector_commands() -> Vec<(&'static str, Vec<String>)> {
    let words = |items: &[&str]| {
        items
            .iter()
            .map(|item| (*item).to_string())
            .collect::<Vec<_>>()
    };
    let journal = [
        "journalctl",
        "--boot",
        "--no-pager",
        "-n",
        "80",
        "--output=short-monotonic",
    ];
    let with = |extra: &[&str]| words(&[&journal[..], extra].concat());

    vec![
        (
            "services",
            words(&[
                "systemctl",
                "show",
                "greetd.service",
                "systemd-logind.service",
                "systemd-udevd.service",
                "--property=Id,ActiveState,SubState,MainPID,Result,ExecMainCode,ExecMainStatus",
            ]),
        ),
        (
            "system_journal",
            with(&[
                "-u",
                "greetd.service",
                "-u",
                "systemd-logind.service",
                "-u",
                "systemd-udevd.service",
            ]),
        ),
        (
            "greeter_journal",
            with(&["SYSLOG_IDENTIFIER=stilra-greeter"]),
        ),
        ("kernel_journal", with(&["--dmesg"])),
    ]
}

/// Write `session-diagnostics.json` after every capture so a killed collector leaves evidence.
pub fn collect(directory: &Path, capture: &Capture, out: &mut dyn Write) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    let path = directory.join("session-diagnostics.json");
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let mut snapshot = Value::obj([
        ("schema_version", 1i64.into()),
        (
            "started_unix_ns",
            i64::try_from(started).unwrap_or(i64::MAX).into(),
        ),
        ("complete", false.into()),
    ]);
    save(&path, &snapshot)?;

    for (name, step) in [("processes", capture.processes), ("drm", capture.drm)] {
        let value = step().unwrap_or_else(|class| Value::obj([("error", class.into())]));
        snapshot.set(name, value);
        save(&path, &snapshot)?;
    }

    snapshot.set("commands", Value::Obj(vec![]));

    for (name, arguments) in collector_commands() {
        let result = (capture.command)(&arguments);

        if let Some(Value::Obj(commands)) = snapshot_commands(&mut snapshot) {
            commands.push((name.to_string(), result));
        }

        save(&path, &snapshot)?;
    }

    snapshot.set("complete", true.into());
    save(&path, &snapshot)?;
    writeln!(out, "Bounded excerpt; full evidence: {}", path.display())?;
    let text = snapshot.pretty();

    writeln!(out, "{}", &text[..text.len().min(EXCERPT_CHARS)])
}

fn snapshot_commands(snapshot: &mut Value) -> Option<&mut Value> {
    match snapshot {
        Value::Obj(fields) => fields
            .iter_mut()
            .find(|(name, _)| name == "commands")
            .map(|(_, value)| value),
        _ => None,
    }
}

/// Collect from this machine into `directory`, printing the bounded excerpt.
pub fn collect_system(directory: &Path) -> io::Result<()> {
    let capture = Capture {
        processes: &|| process_state(Path::new("/proc"), None),
        drm: &|| drm_state(Path::new("/sys/class/drm")),
        command: &run_command,
    };

    collect(directory, &capture, &mut io::stdout())
}
