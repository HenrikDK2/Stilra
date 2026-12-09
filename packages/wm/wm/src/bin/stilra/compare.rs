//! `stilra hdr compare [OUTPUT]`: the guided SDR/HDR test-card comparison.
//!
//! Shows `wm-calibrate card` in SDR, then in HDR at the current SDR white, 75 % and 50 %
//! of it, one full run of on-screen questions per variant. Every variant, the status
//! after each switch, the card's own timestamps and the answers go to
//! `$XDG_STATE_HOME/stilra/hdr-compare-<unix seconds>.txt`. Nothing is persisted to the
//! config; the starting mode and white come back on exit, Escape, error and signals
//! (the white as a runtime value, the one thing the control protocol cannot unset).
//!
//! Not run: the metadata variants (`hdr-metadata = content|none`) have no runtime
//! control command yet; the report names them as skipped.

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

/// The card does not take answers before this long after it appeared.
const SETTLE_SECONDS: u32 = 6;
const MIN_WHITE: u32 = 80;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Variant {
    id: String,
    hdr: bool,
    /// SDR white nits in HDR mode; `None` leaves it as it is (SDR).
    white: Option<u32>,
}

/// SDR, then HDR at 100 %, 75 % and 50 % of the starting white.
fn variants(white: u32) -> Vec<Variant> {
    let mut list = vec![Variant {
        id: "sdr".into(),
        hdr: false,
        white: None,
    }];

    for percent in [100, 75, 50] {
        list.push(Variant {
            id: format!("hdr-white{percent}"),
            hdr: true,
            white: Some((white * percent / 100).max(MIN_WHITE)),
        });
    }

    list
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Status {
    hdr: bool,
    white: u32,
}

/// `mode=HDR white=400 nits ...` or `mode=SDR ... hdr-white=400 nits ...`.
fn parse_status(text: &str) -> Result<Status, String> {
    if let Some(reason) = text.split("hdr-capable=no").nth(1) {
        return Err(format!(
            "output is not HDR-capable{}",
            reason.lines().next().unwrap_or("")
        ));
    }

    let hdr = text.contains("mode=HDR");
    let white = text
        .split_whitespace()
        .find_map(|word| {
            word.strip_prefix("white=")
                .or(word.strip_prefix("hdr-white="))
                .and_then(|nits| nits.parse().ok())
        })
        .ok_or("cannot read the SDR white from hdr status")?;

    Ok(Status { hdr, white })
}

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

/// Puts the starting mode and white back when dropped.
struct Restore {
    output: String,
    start: Status,
    now: Status,
}

impl Restore {
    fn set(&mut self, hdr: bool, white: Option<u32>) -> Result<String, String> {
        let output = &self.output;

        if hdr != self.now.hdr {
            request(&format!("hdr {}{output}", if hdr { "on" } else { "off" }))?;
            self.now.hdr = hdr;
        }

        if let Some(nits) = white.filter(|nits| *nits != self.now.white) {
            request(&format!("hdr white {nits}{output}"))?;
            self.now.white = nits;
        }

        request(&format!("hdr status{output}"))
    }
}

impl Drop for Restore {
    fn drop(&mut self) {
        let (hdr, white) = (self.start.hdr, self.start.white);

        // White first, in the mode we are in: a mode switch is a modeset.
        let now = self.now.hdr;
        let result = self.set(now, Some(white)).and_then(|_| self.set(hdr, None));

        match result {
            Ok(status) => println!("restored: {status}"),
            Err(error) => eprintln!("stilra: could not restore the starting mode: {error}"),
        }
    }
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
    report.line(concat!(
        "skipped variant=hdr-metadata-content/none reason=\"no runtime control command ",
        "for hdr-metadata; needs a new ctl command\""
    ));

    let mut restore = Restore {
        output,
        now: Status { ..start },
        start,
    };

    let all = variants(restore.start.white);

    for variant in &all {
        let label = format!(
            "{}{}",
            if variant.hdr { "HDR" } else { "SDR" },
            variant
                .white
                .map_or(String::new(), |nits| format!(" white {nits} nits"))
        );
        let status = restore.set(variant.hdr, variant.white)?;

        println!("{}/{}: {label}", variant.id, all.len());
        report.line(&format!(
            "variant={} set {}",
            variant.id,
            status.replace('\n', " | ")
        ));

        let verified = parse_status(&status)?;

        if verified.hdr != variant.hdr || variant.white.is_some_and(|nits| nits != verified.white) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variants_follow_the_starting_white() {
        let ids: Vec<_> = variants(400)
            .iter()
            .map(|v| (v.id.clone(), v.hdr, v.white))
            .collect();

        assert_eq!(
            ids,
            [
                ("sdr".to_owned(), false, None),
                ("hdr-white100".to_owned(), true, Some(400)),
                ("hdr-white75".to_owned(), true, Some(300)),
                ("hdr-white50".to_owned(), true, Some(200)),
            ]
        );
        assert_eq!(variants(100)[3].white, Some(80), "the ctl floor is 80 nits");
    }

    #[test]
    fn status_reads_both_modes() {
        let hdr = "DP-1: mode=HDR white=350 nits (source edid) peak=1000";
        let sdr = "DP-1: mode=SDR white=panel (OSD) hdr-white=300 nits (source default)";

        assert_eq!(
            parse_status(hdr),
            Ok(Status {
                hdr: true,
                white: 350
            })
        );
        assert_eq!(
            parse_status(sdr),
            Ok(Status {
                hdr: false,
                white: 300
            })
        );
        assert!(parse_status("DP-1: mode=SDR hdr-capable=no (EDID)").is_err());
    }
}
