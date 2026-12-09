//! `stilra hdr compare [OUTPUT]`: the guided SDR/HDR test-card comparison.
//!
//! Shows `wm-calibrate card` in SDR, then in HDR at the current SDR white with each
//! `hdr metadata` variant (content, none, capped), then at 75 % and 50 % of the white
//! with content metadata, one full run of on-screen questions per variant. The card
//! settles 6 s after it appears, so a monitor that blanks on an infoframe change has
//! recovered before answers count. Every variant, the status and committed infoframe
//! bytes after each switch, the card's own timestamps and the answers go to
//! `$XDG_STATE_HOME/stilra/hdr-compare-<unix seconds>.txt`. Nothing is persisted to the
//! config; the starting mode and white and the `content` metadata come back on exit,
//! Escape, error and signals (the white as a runtime value, the one thing the control
//! protocol cannot unset).

use crate::request;
use std::{
    env,
    fs::{self, File},
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use stilra_sys::event::{SignalEvent, SignalWatch};

#[path = "variants.rs"]
mod variants;
use variants::{CONTENT, Restore, SETTLE_SECONDS, Status, Variant, infoframe, parse_status};

fn unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis())
}

fn report_path() -> Result<PathBuf, String> {
    let base = match env::var_os("XDG_STATE_HOME") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => PathBuf::from(env::var_os("HOME").ok_or("HOME is not set")?).join(".local/state"),
    };

    let dir = base.join("stilra");
    fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;

    Ok(dir.join(format!("hdr-compare-{}.txt", unix_ms() / 1000)))
}

fn card_program() -> PathBuf {
    env::var_os("STILRA_CALIBRATE")
        .map(PathBuf::from)
        .or_else(|| {
            let sibling = env::current_exe().ok()?.with_file_name("wm-calibrate");

            sibling.exists().then_some(sibling)
        })
        .unwrap_or_else(|| "wm-calibrate".into())
}

struct Report(File);

impl Report {
    fn line(&mut self, text: &str) {
        let _ = writeln!(self.0, "{} {text}", unix_ms());
    }
}

enum Outcome {
    Done,
    Aborted,
}

fn spawn_card(label: &str, signals: &SignalWatch) -> Result<Child, String> {
    let mut command = Command::new(card_program());
    command
        .args([
            "card",
            "--label",
            label,
            "--settle",
            &SETTLE_SECONDS.to_string(),
        ])
        .stdout(Stdio::piped());
    signals.restore_in_child(&mut command);

    command
        .spawn()
        .map_err(|error| format!("wm-calibrate: {error}"))
}

/// Runs one card to its end, copying its protocol lines into the report.
fn ask(
    variant: &Variant,
    label: &str,
    report: &mut Report,
    signals: &mut SignalWatch,
) -> Result<Outcome, String> {
    let mut child = spawn_card(label, signals)?;
    let stdout = child.stdout.take().ok_or("no card output")?;
    let (lines, input) = mpsc::channel();

    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if lines.send(line).is_err() {
                break;
            }
        }
    });

    let mut outcome = Outcome::Aborted;

    loop {
        if matches!(signals.read(), Ok(Some(SignalEvent::Stop))) {
            let _ = child.kill();
            let _ = child.wait();
            report.line(&format!("variant={} interrupted by signal", variant.id));

            return Err("interrupted".into());
        }

        match input.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => {
                if line.starts_with("done") {
                    outcome = Outcome::Done;
                }

                report.line(&format!("variant={} card {line}", variant.id));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let status = child.wait().map_err(|error| error.to_string())?;

    if !status.success() && status.code() != Some(3) {
        return Err(format!("wm-calibrate card ended with {status}"));
    }

    Ok(outcome)
}

pub fn run(args: &[String]) -> Result<(), String> {
    let output = args
        .first()
        .map(|name| format!(" {name}"))
        .unwrap_or_default();
    let text = request(&format!("hdr status{output}"))?;
    let start = parse_status(&text)?;
    let path = report_path()?;
    let mut report =
        Report(File::create(&path).map_err(|error| format!("{}: {error}", path.display()))?);
    // Blocks SIGINT/SIGTERM/SIGHUP so they arrive here, not as a kill without restore.
    let mut signals = SignalWatch::shutdown_only().map_err(|error| error.to_string())?;

    println!("report: {}", path.display());
    report.line(&format!(
        "start output={output:?} {}",
        text.replace('\n', " | ")
    ));

    let mut restore = Restore {
        output,
        now: Status { ..start },
        start,
        metadata: CONTENT,
    };

    let all = variants::variants(restore.start.white);

    for variant in &all {
        let label = format!(
            "{}{}{}",
            if variant.hdr { "HDR" } else { "SDR" },
            variant
                .white
                .map_or(String::new(), |nits| format!(" white {nits} nits")),
            variant
                .metadata
                .map_or(String::new(), |mode| format!(" metadata {mode}"))
        );
        let status = restore.set(variant.hdr, variant.white, variant.metadata)?;

        println!("{}/{}: {label}", variant.id, all.len());
        report.line(&format!(
            "variant={} metadata={} set {}",
            variant.id,
            variant.metadata.unwrap_or("-"),
            status.replace('\n', " | ")
        ));
        report.line(&format!(
            "variant={} infoframe {}",
            variant.id,
            infoframe(&status).unwrap_or("none (SDR)")
        ));

        let verified = parse_status(&status)?;

        let shown = infoframe(&status).and_then(|line| line.split_whitespace().next());

        if verified.hdr != variant.hdr
            || variant.white.is_some_and(|nits| nits != verified.white)
            || variant
                .metadata
                .is_some_and(|mode| shown != Some(&format!("runtime={mode}")[..]))
        {
            return Err(format!(
                "{}: status does not show the switch ({status})",
                variant.id
            ));
        }

        if let Outcome::Aborted = ask(variant, &label, &mut report, &mut signals)? {
            report.line("aborted by the owner (Escape)");
            println!("aborted");

            break;
        }
    }

    println!("report: {}", path.display());

    Ok(())
}
