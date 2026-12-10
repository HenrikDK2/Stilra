//! `bench-files-compress`: one headless archive creation per supported format
//! (port of scripts/bench/bench-files-compress and scripts/fixtures/files_compress_flow.py).
//!
//! The archiver the app launches is a wrapper script that runs this tool's hidden
//! `bench-archiver-peak` command, which reports the peak resident set of `bsdtar`.

use super::deadline::Deadline;
use super::files_run::{FilesRun, Setup, config, start};
use super::panel_steps::driver;
use crate::common::json::Json;
use crate::common::{Result, finish};
use crate::proc::cpu_time;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const FORMATS: [&str; 4] = ["zip", "tar.gz", "tar.xz", "tar"];
const INPUT_BYTES: u64 = 64 * 1024 * 1024;
const MARKER_WAIT: Duration = Duration::from_secs(30);

/// 64 MiB made of 64 blocks of 512 KiB pseudo-random bytes, each followed by as many zeros.
fn prepare(home: &Path) -> Result<()> {
    let mut state: u64 = 22;
    let random: Vec<u8> = (0..512 * 1024)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 24) as u8
        })
        .collect();
    let zeros = vec![0u8; random.len()];
    let path = home.join("input");
    let mut stream = fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;

    for _ in 0..64 {
        stream
            .write_all(&random)
            .and_then(|()| stream.write_all(&zeros))
            .map_err(|e| e.to_string())?;
    }

    Ok(())
}

fn find_tool(name: &str) -> Result<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();

    std::env::split_paths(&path)
        .map(|directory| directory.join(name))
        .find(|candidate| candidate.is_file())
        .ok_or_else(|| format!("{name} not on PATH"))
}

/// Install the wrapper the app runs as its archiver.
fn wrapper(parent: &Path, tool: &Path, report: &Path) -> Result<PathBuf> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let path = parent.join("archiver");
    let script = format!(
        "#!/bin/sh\nexec '{}' bench-archiver-peak '{}' '{}' \"$@\"\n",
        me.display(),
        report.display(),
        tool.display()
    );
    fs::write(&path, script).map_err(|e| format!("{}: {e}", path.display()))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;

    Ok(path)
}

fn peak_kib(pid: u32) -> u64 {
    let text = fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();

    text.lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .and_then(|rest| rest.split_whitespace().next()?.parse().ok())
        .unwrap_or(0)
}

/// Hidden command: `REPORT TOOL ARGS...` runs the tool and records its peak RSS.
pub fn peak(args: &[String]) -> std::process::ExitCode {
    finish(peak_body(args))
}

fn peak_body(args: &[String]) -> Result<()> {
    let [report, tool, rest @ ..] = args else {
        return Err("usage: bench-archiver-peak REPORT TOOL [ARGS...]".into());
    };

    let mut child = Command::new(tool)
        .args(rest)
        .stdin(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("{tool}: {e}"))?;
    let mut highest = 0;

    let status = loop {
        highest = highest.max(peak_kib(child.id()));

        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }

        std::thread::sleep(Duration::from_millis(1));
    };

    fs::write(report, highest.to_string()).map_err(|e| format!("{report}: {e}"))?;

    std::process::exit(status.code().unwrap_or(1))
}

/// Wait until the app trace has shown every pattern, in any order.
fn traces(run: &mut FilesRun, patterns: &[&'static str]) -> Result<()> {
    let mut pending: Vec<&str> = patterns.to_vec();

    while !pending.is_empty() {
        let seen = run.until("trace line", |text| {
            pending.iter().any(|p| text.contains(p))
        })?;
        pending.retain(|pattern| !seen.contains(pattern));
    }

    Ok(())
}

/// Wait for the archiver's readiness marker and consume it.
fn wait_for_archiver(marker: &Path) -> Result<()> {
    let start = Instant::now();

    while start.elapsed() < MARKER_WAIT {
        if marker.exists() {
            return fs::remove_file(marker).map_err(|e| e.to_string());
        }

        std::thread::sleep(Duration::from_millis(2));
    }

    Err("timed out waiting for the Files archiver readiness marker".into())
}

fn measure(release: &Path, parent: &Path, tool: &Path, suffix: &str) -> Result<Json> {
    let report = parent.join("maxrss");
    let archiver = wrapper(parent, tool, &report)?;
    let marker = parent.join("ready");
    let mut setup = Setup::new("1280x800");
    setup.config = format!(
        "{}files {{\n    archiver = \"{}\"\n    compress-format = {suffix}\n}}\n",
        config(),
        archiver.display()
    );
    setup.app_env = vec![
        (
            "WM_FILES_TRACE_ARCHIVER_READY".to_owned(),
            marker.display().to_string(),
        ),
        ("WAYLAND_DEBUG".to_owned(), "client".to_owned()),
    ];
    let mut run = start(release, &setup, prepare)?;
    traces(&mut run, &["files-ready", "files-listed n="])?;
    wait_for_archiver(&marker)?;
    let mut pointer = driver(&mut run.session, "pointer")?;
    pointer.run("move 300 103")?;
    pointer.run("button right down")?;
    run.line("files-menu-ready")?;
    pointer.run("button right up")?;
    run.session.send(&["End", "Return"])?;
    run.line("files-compress-dialog")?;
    run.line(r"<- wl_keyboard@\d+\.enter,")?;
    let before = cpu_time(run.app.pid)?;
    let start = Instant::now();
    run.session.send(&["Return"])?;
    run.line("files-op-done kind=compress status=ok")?;
    let wall = start.elapsed().as_secs_f64();
    let cpu_ms = (cpu_time(run.app.pid)? - before) as f64 / 1e6;
    let archive = run.home.join(format!("input.{suffix}"));
    let size = fs::metadata(&archive)
        .map_err(|e| format!("{}: {e}", archive.display()))?
        .len();
    let peak: u64 = fs::read_to_string(&report)
        .map_err(|e| format!("{}: {e}", report.display()))?
        .trim()
        .parse()
        .map_err(|_| "bad peak report".to_owned())?;
    let round = |value: f64| Json::Num((value * 100.0).round() / 100.0);
    let fields = vec![
        ("format", Json::Str(suffix.to_owned())),
        ("input_MB_s", round(INPUT_BYTES as f64 / 1e6 / wall)),
        ("app_CPU_ms", round(cpu_ms)),
        ("child_peak_RSS_KiB", Json::Num(peak as f64)),
        ("output_bytes", Json::Num(size as f64)),
    ];

    Ok(Json::Obj(
        fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
    ))
}

pub fn run(args: &[String]) -> std::process::ExitCode {
    finish(body(args))
}

fn body(args: &[String]) -> Result<()> {
    let release = Path::new(
        args.first()
            .ok_or("usage: bench-files-compress RELEASE [FORMAT...]")?,
    )
    .canonicalize()
    .map_err(|e| e.to_string())?;
    let tool = find_tool("bsdtar")?;

    let formats: Vec<&str> = match &args[1..] {
        [] => FORMATS.to_vec(),
        given => given.iter().map(String::as_str).collect(),
    };

    if let Some(bad) = formats.iter().find(|suffix| !FORMATS.contains(suffix)) {
        return Err(format!(
            "Choose an archive format from {}: not {bad}",
            FORMATS.join(", ")
        ));
    }

    let _deadline = Deadline::arm(120, "files compression benchmark");
    let parent = std::env::temp_dir().join(format!("files-compress-bench-{}", std::process::id()));
    fs::create_dir_all(&parent).map_err(|e| e.to_string())?;
    let result = formats.iter().try_for_each(|suffix| {
        let row = measure(&release, &parent, &tool, suffix)?;
        println!("{}", row.write());

        Ok(())
    });
    let _ = fs::remove_dir_all(&parent);

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_is_sixty_four_mebibytes() {
        let home = std::env::temp_dir().join(format!("compress-input-{}", std::process::id()));
        fs::create_dir_all(&home).expect("dir");
        prepare(&home).expect("prepare");
        let length = fs::metadata(home.join("input")).expect("file").len();
        let _ = fs::remove_dir_all(&home);

        assert_eq!(length, INPUT_BYTES);
    }

    #[test]
    fn peak_of_this_process_is_readable() {
        assert!(peak_kib(std::process::id()) > 0);
    }

    #[test]
    fn unknown_tools_are_reported() {
        assert!(find_tool("definitely-not-a-tool-name").is_err());
    }
}
