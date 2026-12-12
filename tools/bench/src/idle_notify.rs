//! bench-idle `notification`: cost of one timed toast while its countdown bar runs and while
//! hover pauses it (owner capture 20261209T181539, E5).
//!
//! A private D-Bus daemon and `stilra-notify` run next to the headless wm (5120x1440@120, scale
//! 1.15, Vulkan). One 20 s toast is shown; window `countdown` samples the daemon's wakes/s, the
//! wm's composed frames/s and loop turns/s after the entry motion settled, then the pointer moves
//! onto the toast and window `paused` samples the same once the hover has stopped the countdown.
//! Plain passes read `/proc` and the wm trace; daemon commits/s need the profiler's `client-commit`
//! spans, so they come from the one profiled pass and fill the plain rows. Calls go through
//! `gdbus` (no D-Bus client library in this crate).

use crate::client::Pipes;
use crate::common::Result;
use crate::idle_evidence::evidence as profile_evidence;
use crate::idle_probe::{counters, rates};
use crate::idle_profile::dump;
use crate::idle_report::mean;
use crate::idle_run::{Run, SIZE, presents, session_args};
use crate::idle_scenarios::{CONFIG, drain, tool};
use crate::session::Session;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

pub const WINDOWS: [&str; 2] = ["countdown", "paused"];
pub const MODES: [&str; 1] = ["vulkan"];
const METRICS: [&str; 4] = [
    "daemon_wakes_s",
    "daemon_commits_s",
    "frames_s",
    "wm_turns_s",
];
const NAME: &str = "org.freedesktop.Notifications";
const TOAST_MS: u32 = 20000;
const WINDOW_S: f64 = 3.0;
/// Entry motion, then hover latency, before a window is read.
const SETTLE: Duration = Duration::from_millis(1500);
/// Toast card in physical px of the 5120x1440 output: top-right corner, 1.15 scale.
const HOVER: (u32, u32) = (4930, 70);

pub const HEADER: &str = concat!(
    "| scenario | window | daemon wakes/s | daemon commits/s | wm frames/s | wm turns/s |\n",
    "|---|---|---:|---:|---:|---:|"
);

fn call(
    address: &str,
    destination: &str,
    path: &str,
    method: &str,
    params: &[&str],
) -> Result<String> {
    let output = Command::new("gdbus")
        .args([
            "call",
            "--address",
            address,
            "--dest",
            destination,
            "--object-path",
            path,
            "--method",
            method,
        ])
        .args(params)
        .output()
        .map_err(|e| format!("gdbus: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "gdbus {method}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub(crate) fn notify(address: &str, title: &str, body: &str) -> Result<()> {
    let params = [
        "Bench",
        "uint32 0",
        "",
        title,
        body,
        "@as []",
        "@a{sv} {}",
        &format!("int32 {TOAST_MS}"),
    ];
    call(
        address,
        NAME,
        "/org/freedesktop/Notifications",
        &format!("{NAME}.Notify"),
        &params,
    )
    .map(|_| ())
}

pub(crate) fn wait_owner(address: &str) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(15);

    while Instant::now() < deadline {
        let reply = call(
            address,
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus.NameHasOwner",
            &[NAME],
        )?;

        if reply.contains("true") {
            return Ok(());
        }

        std::thread::sleep(Duration::from_millis(100));
    }

    Err(format!("nobody owns {NAME}"))
}

type Sample = (
    std::collections::BTreeMap<String, f64>,
    std::collections::BTreeMap<String, f64>,
    (f64, f64),
);

/// `WINDOW_S` seconds of the daemon and wm: (daemon rates, wm rates, (start, end)).
fn sample(daemon: u32, wm: u32) -> Result<Sample> {
    let before = (counters(daemon)?, counters(wm)?);
    std::thread::sleep(Duration::from_secs_f64(WINDOW_S));
    let after = (counters(daemon)?, counters(wm)?);

    Ok((
        rates(&before.0, &after.0),
        rates(&before.1, &after.1),
        (before.1.at, after.1.at),
    ))
}

/// Both windows of one toast: `<window>_<metric>` keys; with `directory`, profiled.
fn measure(bin: &Path, directory: Option<&Path>) -> Result<Run> {
    let mut env = vec![("WM_VK_RENDER_NODE", "0".to_owned())];

    if let Some(directory) = directory {
        fs::create_dir_all(directory).map_err(|e| e.to_string())?;
        env.push((
            "WM_PROFILE",
            fs::canonicalize(directory)
                .map_err(|e| e.to_string())?
                .display()
                .to_string(),
        ));
        env.push(("STILRA_PROFILE", "1".into()));
    }

    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let args = session_args("notification", "sdr");
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut session = Session::start(bin, &args, &env, Some(CONFIG))?;
    let address = format!("unix:path={}/session-bus", session.path.display());
    let config = std::env::var("DBUS_TEST_SESSION_CONFIG").ok();
    let mode = config.map_or_else(
        || "--session".to_owned(),
        |file| format!("--config-file={file}"),
    );
    let mut bus = session.spawn(
        Path::new("dbus-daemon"),
        &[
            &mode,
            "--nofork",
            "--print-address=1",
            &format!("--address={address}"),
        ],
        &[],
        Pipes {
            stdin: false,
            stdout: true,
            stderr: false,
        },
    )?;
    bus.wait_stdout("unix:")?;
    // Python passed the session environment to the daemon too
    // (WM_VK_RENDER_NODE changes its renderer).
    let inherited: Vec<(String, String)> = env
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    let daemon = session.spawn(
        &bin.join("stilra-notify"),
        &[] as &[&str],
        &inherited,
        Pipes {
            stdin: false,
            stdout: false,
            stderr: false,
        },
    )?;
    wait_owner(&address)?;
    notify(&address, "Bench toast", "countdown bar")?;
    std::thread::sleep(SETTLE);
    let mut samples = vec![("countdown", sample(daemon.pid, session.wm_pid)?)];
    let mut pointer = tool(
        &mut session,
        bin,
        &["pointer"],
        &[("WM_BENCH_SIZE", SIZE)],
        Pipes {
            stdin: true,
            stdout: true,
            stderr: false,
        },
    )?;
    drain(pointer.stdout.take().ok_or("pointer stdout")?);
    pointer.send(&format!("move {} {}\n", HOVER.0, HOVER.1))?;
    std::thread::sleep(SETTLE);
    samples.push(("paused", sample(daemon.pid, session.wm_pid)?));

    if let Some(directory) = directory {
        dump(&session.path, "wm-test", directory)?;
    }

    session.finish()?;
    let trace = fs::read_to_string(session.path.join("trace")).map_err(|e| e.to_string())?;

    windows_row(samples, &trace, directory)
}

/// `<window>_<metric>` rows of both windows; with `directory`, the profiled evidence too.
fn windows_row(samples: Vec<(&str, Sample)>, trace: &str, directory: Option<&Path>) -> Result<Run> {
    let mut run = Run::default();

    for (name, (daemon_rates, wm_rates, (start, end))) in samples {
        let mut put = |key: &str, value: f64| run.metrics.insert(format!("{name}_{key}"), value);
        put("daemon_wakes_s", daemon_rates["wakes_s"]);
        put("daemon_cpu", daemon_rates["cpu"]);
        put("wm_turns_s", wm_rates["turns_s"]);
        put("wm_cpu", wm_rates["cpu"]);
        put(
            "frames_s",
            presents(trace, start, end) as f64 / (end - start),
        );

        if let Some(directory) = directory {
            let profile = profile_evidence(directory, start, end)?;
            run.metrics
                .insert(format!("{name}_daemon_commits_s"), profile.get("commits_s"));
            let list: Vec<String> = profile
                .sources
                .iter()
                .take(6)
                .map(|(source, rate)| format!("{source} {rate:.1}"))
                .collect();
            run.notes.push(format!(
                "{name} wm wakes/s by source (profiled): {}",
                list.join(", ")
            ));
        }
    }

    Ok(run)
}

/// `runs` plain passes plus one profiled pass whose commits/s fill every plain row.
pub fn run(
    bin: &Path,
    _mode: &str,
    runs: usize,
    _window: f64,
    directory: &Path,
) -> Result<(Vec<Run>, Run)> {
    let mut plain = (0..runs)
        .map(|_| measure(bin, None))
        .collect::<Result<Vec<Run>>>()?;
    let profiled = measure(bin, Some(directory))?;

    for row in &mut plain {
        for name in WINDOWS {
            let key = format!("{name}_daemon_commits_s");
            row.metrics.insert(key.clone(), profiled.metrics[&key]);
        }
    }

    Ok((plain, profiled))
}

pub fn table(label: &str, rows: &[Run]) -> String {
    let lines: Vec<String> = WINDOWS
        .iter()
        .map(|name| {
            let cells: Vec<String> = METRICS
                .iter()
                .map(|key| format!("{:.1}", mean(rows, &format!("{name}_{key}"))))
                .collect();
            format!("| {label} | {name} | {} |", cells.join(" | "))
        })
        .collect();

    lines.join("\n")
}

/// Profiled wm wakes by source per window (never gated).
pub fn evidence(label: &str, profiled: &Run) -> Vec<String> {
    profiled
        .notes
        .iter()
        .map(|note| format!("  {label} {note}"))
        .collect()
}
