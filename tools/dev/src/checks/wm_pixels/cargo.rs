//! One cargo run of the pixel test, streamed to the console and a log, then judged from the log.

use crate::common::{Result, repo};
use regex_lite::Regex;
use std::io::{BufRead, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;

pub const TEST: &str =
    "render::gpu::propagation::tests::pixels::propagated_cached_pixels_match_complete_refiltering";

fn command() -> Vec<&'static str> {
    vec![
        "cargo",
        "test",
        "--locked",
        "--profile",
        "flow",
        "-p",
        "stilra-wm",
        "--lib",
        TEST,
        "--",
        "--exact",
        "--nocapture",
        "--test-threads=1",
    ]
}

/// Judge the cargo output: no skips, the one test passed, one successful result line.
pub fn judge(text: &str) -> Result<()> {
    let skipped = Regex::new(r"(?i)\bskip(?:ped|ping)?\b").expect("static pattern");

    if skipped.is_match(text) {
        return Err("skipped test or Vulkan path".into());
    }

    // With --nocapture, renderer diagnostics can split libtest's status line.
    let renderer = Regex::new(r"WM pixel renderer: [^\n]+\n").expect("static pattern");
    let status = renderer.replace_all(text, "");
    let line = format!("test {TEST} ... ok");

    if status.lines().filter(|l| *l == line).count() != 1 {
        return Err("missing or duplicate passing pixel test".into());
    }

    let results: Vec<&str> = text
        .lines()
        .filter(|l| l.starts_with("test result:"))
        .collect();

    if results.len() != 1
        || !results[0].starts_with("test result: ok. 1 passed; 0 failed; 0 ignored;")
    {
        return Err("expected one successful test result".into());
    }

    Ok(())
}

fn pump(source: impl std::io::Read, sink: &Mutex<std::fs::File>) {
    let mut reader = std::io::BufReader::new(source);
    let mut line = Vec::new();

    while reader.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        if let Ok(mut log) = sink.lock() {
            let _ = log.write_all(&line);
            let _ = log.flush();
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(&line);
            let _ = out.flush();
        }

        line.clear();
    }
}

/// Run the pixel test writing its evidence to `folder` (created here; must not exist).
pub fn run(folder: &Path) -> Result<()> {
    std::fs::create_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let log_path = folder.with_extension("log");
    let log = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&log_path)
        .map_err(|e| format!("{}: {e}", log_path.display()))?;
    let sink = Mutex::new(log);
    let args = command();
    let mut child = Command::new(args[0])
        .args(&args[1..])
        .current_dir(repo::root())
        .env("STILRA_PIXEL_DIR", folder)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: {e}", args[0]))?;
    let (out, err) = (
        child.stdout.take().expect("piped"),
        child.stderr.take().expect("piped"),
    );

    std::thread::scope(|scope| {
        scope.spawn(|| pump(out, &sink));
        scope.spawn(|| pump(err, &sink));
    });

    let status = child.wait().map_err(|e| format!("cargo: {e}"))?;

    if !status.success() {
        return Err(format!("Cargo exited with {}", status.code().unwrap_or(-1)));
    }

    let text = std::fs::read(&log_path).map_err(|e| format!("{}: {e}", log_path.display()))?;

    judge(&String::from_utf8_lossy(&text))
}
