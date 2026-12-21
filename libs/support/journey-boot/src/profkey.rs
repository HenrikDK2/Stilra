//! Case `profile-key`: the profile key (Super+Shift+F12) records until it is pressed again, asks
//! for the workload and saves a zip with a trace; the profiler informs by notification only, never by a banner (a banner
//! makes every frame CPU-composed while it shows) and a Vulkan session CPU-scales no frame.
//! The recording runs on the session's virtual clock, so the case takes seconds.

use crate::flags;
use crate::host::Host;
use crate::proflogs::{Case, KEY_ENTER, chord, with_desktop};
use crate::session::{Desktop, Options};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const KEY_LEFTSHIFT: u32 = 42;
const KEY_F12: u32 = 88;
const KEY_SUPER: u32 = 125;
/// The workload description typed into the dialog, and its keys.
const WORKLOAD: &str = "boot";
const WORKLOAD_KEYS: [u32; 4] = [48, 24, 24, 20];
const SAVING: &str = "Profile captured, saving…";
/// `state/lazy.rs` gate bit 16: a banner gates the surface.
const BANNER_GATE: u64 = 1 << 16;
const STEP: Duration = Duration::from_secs(60);

pub const CASE: Case = Case {
    name: "profile-key",
    doc: "docs/usage/troubleshooting.md#troubleshooting",
    risk: "the profile key shows a banner (CPU-composed frames), CPU-scales a Vulkan frame, \
           saves before the second press, or drops the recording or its workload",
    run,
};

/// `stilra-profile` as the built binary under test, read-only at [`flags::BIN`].
pub(crate) fn install_profiler(host: &Host, desktop: &Desktop) -> io::Result<()> {
    if !host.binaries.join("stilra-profile").is_file() {
        return Err(io::Error::other("stilra-profile is not built"));
    }

    desktop.dir.shim(
        "stilra-profile",
        &format!("#!/bin/sh\nexec {}/stilra-profile \"$@\"\n", flags::BIN),
    )
}

/// Frames a desktop may take to settle before an idle window starts.
const SETTLE_FRAMES: usize = 600;

/// Step the virtual clock one frame at a time until the compositor reports idle and two
/// captured frames in a row match: first paints and llvmpipe shader compiles then happen
/// before an idle window opens, not inside it.
pub(crate) fn settle(desktop: &mut Desktop) -> io::Result<()> {
    let mut last = Vec::new();

    for _ in 0..SETTLE_FRAMES {
        let idle = desktop.control().advance_clock(16_666_667)?;
        let frame = desktop.control().frame()?;

        if idle && !frame.pixels.is_empty() && frame.pixels == last {
            return Ok(());
        }

        last = frame.pixels;
    }

    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "the desktop did not settle",
    ))
}

fn archives(home: &Path) -> Vec<PathBuf> {
    fs::read_dir(home)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("stilra-report-") && name.ends_with(".zip"))
        })
        .collect()
}

/// Wait for `ready` on a 10 ms tick (a log line and a written file have no event source).
fn until<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> io::Result<T> {
    let deadline = Instant::now() + STEP;

    loop {
        if let Some(found) = ready() {
            return Ok(found);
        }

        if Instant::now() > deadline {
            return Err(io::Error::other(format!("timed out waiting for {what}")));
        }

        std::thread::sleep(Duration::from_millis(10));
    }
}

fn banner_check(archive: &Path, work: &Path) -> io::Result<()> {
    let out = work.join("unzipped");
    let status = Command::new("unzip")
        .args(["-o", "-q"])
        .arg(archive)
        .arg("-d")
        .arg(&out)
        .status()?;

    if !status.success() {
        return Err(io::Error::other("unzip of the profile failed"));
    }

    let trace = fs::read_dir(&out)?
        .flatten()
        .map(|entry| entry.path().join("wm.trace.json"))
        .find(|path| path.is_file())
        .ok_or_else(|| io::Error::other("no wm.trace.json in the profile zip"))?;
    let text = fs::read_to_string(trace)?;
    let events: Vec<&str> = text.split("\"name\":").skip(1).collect();
    let gated = events.iter().any(|event| {
        event.starts_with("\"surface-lazy-gate\"")
            && event
                .split("\"arg1\":")
                .nth(1)
                .and_then(|rest| rest.split([',', '}']).next())
                .and_then(|number| number.trim().parse::<u64>().ok())
                .is_some_and(|arg| arg & BANNER_GATE != 0)
    });

    if gated {
        return Err(io::Error::other(
            "profiling showed a banner (lazy gate bit 16)",
        ));
    }

    if events
        .iter()
        .any(|event| event.starts_with("\"scale\"") && event.contains("\"ph\":\"X\""))
    {
        return Err(io::Error::other("CPU scale stage on a Vulkan session"));
    }

    Ok(())
}

/// Types a description into the dialog a manual save opens and returns the finished zip, which
/// must carry it.
fn answer_and_collect(desktop: &mut Desktop) -> io::Result<PathBuf> {
    let home = desktop.dir.home.clone();
    let dialog = desktop
        .control()
        .wait_windows(STEP, |windows| {
            windows.iter().any(|window| window.app_id == "zenity")
        })?
        .into_iter()
        .find(|window| window.app_id == "zenity")
        .ok_or_else(|| io::Error::other("no workload dialog"))?;
    desktop.control().focus(dialog.id)?;

    for key in WORKLOAD_KEYS.into_iter().chain([KEY_ENTER]) {
        chord(desktop.control(), &[key])?;
    }

    let archive = until("the profile zip", || archives(&home).pop())?;
    let capture = member(&archive, "/capture.json")?;

    if !capture.contains(&format!("\"workload\": \"{WORKLOAD}\"")) {
        return Err(io::Error::other(format!(
            "the zip lacks the typed workload: {capture}"
        )));
    }

    Ok(archive)
}

fn steps(desktop: &mut Desktop) -> io::Result<()> {
    let home = desktop.dir.home.clone();
    let log =
        |desktop: &Desktop, needle: &str| desktop.log_tail("wm.log", 1 << 20).contains(needle);
    chord(desktop.control(), &[KEY_SUPER, KEY_LEFTSHIFT, KEY_F12])?;
    until("the recording notice", || {
        log(
            desktop,
            "Profiling… press Super+Shift+F12 again to stop and save",
        )
        .then_some(())
    })?;
    desktop.control().advance_clock(31_000_000_000)?;

    if log(desktop, SAVING) || !archives(&home).is_empty() {
        return Err(io::Error::other(
            "the recording ended before the second press",
        ));
    }

    chord(desktop.control(), &[KEY_SUPER, KEY_LEFTSHIFT, KEY_F12])?;
    until("the saving notice", || log(desktop, SAVING).then_some(()))?;
    let archive = answer_and_collect(desktop)?;

    banner_check(&archive, &home)
}

fn run(host: &Host, index: usize) -> io::Result<()> {
    let options = Options {
        name: format!("profile-key-{index}"),
        config: String::new(),
        desktop_entries: Vec::new(),
        env: Vec::new(),
    };

    with_desktop(
        host,
        &options,
        |desktop| install_profiler(host, desktop),
        |desktop, ()| steps(desktop),
    )
}

fn segments(home: &Path) -> bool {
    let Ok(sessions) = fs::read_dir(home.join("state/stilra/profiles")) else {
        return false;
    };

    sessions.flatten().any(|session| {
        fs::read_dir(session.path())
            .into_iter()
            .flatten()
            .flatten()
            .any(|file| file.file_name().to_string_lossy().ends_with(".seg"))
    })
}

/// The one member of the zip whose name ends with `suffix`, as text.
fn member(archive: &Path, suffix: &str) -> io::Result<String> {
    let listing = Command::new("unzip").arg("-Z1").arg(archive).output()?;
    let names = String::from_utf8_lossy(&listing.stdout).into_owned();
    let name = names
        .lines()
        .find(|name| name.ends_with(suffix))
        .ok_or_else(|| io::Error::other(format!("no {suffix} in the profile zip")))?;
    let out = Command::new("unzip")
        .arg("-p")
        .arg(archive)
        .arg(name)
        .output()?;

    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn session_steps(desktop: &mut Desktop) -> io::Result<()> {
    let home = desktop.dir.home.clone();
    desktop.control().wait_windows(STEP, |windows| {
        windows
            .iter()
            .any(|window| window.app_id == "profile-session")
    })?;
    // The terminal repaints without pause; the recorder drains a segment each time a sample
    // lane fills (volume, not time), so the first one appears after real repaints.
    until("a session segment on the disk", || {
        segments(&home).then_some(())
    })?;

    chord(desktop.control(), &[KEY_SUPER, KEY_LEFTSHIFT, KEY_F12])?;
    let archive = answer_and_collect(desktop)?;
    let index = member(&archive, "session-segments/index.json")?;
    let status = member(&archive, "/session.recording.json")?;

    if !index.contains("first_ns")
        || !status.contains("\"enabled\":true")
        || status.contains("\"segments\":0,")
    {
        return Err(io::Error::other(format!(
            "session zip incomplete: {status}"
        )));
    }

    banner_check(&archive, &home)
}

fn run_session(host: &Host, index: usize) -> io::Result<()> {
    let options = Options {
        name: format!("profile-session-{index}"),
        config: "app term {\n start = foot -a profile-session sh -c \"yes 0123456789abcdef\"\n}\n"
            .into(),
        desktop_entries: Vec::new(),
        env: vec![("STILRA_PROFILE", "1".into())],
    };

    with_desktop(
        host,
        &options,
        |desktop| install_profiler(host, desktop),
        |desktop, ()| session_steps(desktop),
    )
}

pub const SESSION: Case = Case {
    name: "profile-session",
    doc: "docs/usage/troubleshooting.md#troubleshooting",
    risk: "STILRA_PROFILE=1 never drains segments to disk, or the save omits the recorded session",
    run: run_session,
};
