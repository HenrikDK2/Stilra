//! Exercise the full binding set in a fresh private session. A sent timestamp is not an
//! outcome. Every binding needs a state transition, a finished artifact or a clean WM exit.
mod apps;
mod dialogs;
mod report;
mod windows;
use report::Evidence;

use super::scene::{self, Scene};
use super::{Duration, Instant, Path, Pipes, Result, Session};
use crate::fixture_io::Scratch;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, Write};

const QUIET: Pipes = Pipes {
    stdin: false,
    stdout: false,
    stderr: false,
};
struct Desktop<'a> {
    session: Session,
    bin: &'a Path,
    report: &'a mut Evidence,
    devices: Scratch,
}

impl<'a> Desktop<'a> {
    fn start(bin: &'a Path, report: &'a mut Evidence, config: &str) -> Result<Self> {
        let devices = Scratch::new("stress-devices").map_err(|e| e.to_string())?;
        let root = devices.path();
        let dimmer = root.join("fixture");
        fs::create_dir(&dimmer)
            .and_then(|()| fs::write(dimmer.join("brightness"), "50"))
            .and_then(|()| fs::write(dimmer.join("max_brightness"), "100"))
            .map_err(|e| e.to_string())?;
        let path = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let keymap = root.join("us-de.xkb");
        fs::write(
            &keymap,
            include_str!("../../../../libs/platform/keymap/src/us-de.xkb"),
        )
        .map_err(|e| e.to_string())?;
        let config = if config.is_empty() {
            String::new()
        } else {
            format!("{config}keyboard-keymap = {}\n", keymap.display())
        };
        let mut session = Session::start_env(
            bin,
            &["--size", "1280x800"],
            &[
                ("WM_TEST_STRESS", Some(&scene::spec())),
                ("OSD_BACKLIGHT_ROOT", root.to_str()),
                ("PATH", Some(&path)),
                ("STILRA_SEEK", None),
                ("WM_BENCH_WATCHERS", None),
                ("WM_TEST_PANEL_MIC_MUTED", None),
                ("WM_TEST_PANEL_AUDIO_PREVIEW", None),
                ("STILRA_PROFILE", None),
                ("WM_PROFILE", None),
                ("STILRA_CTL", None),
                ("GREETD_SOCK", None),
                ("STILRA_GREETER_USERS", Some("fixture")),
            ],
            Some(&config),
        )?;
        let log = session.wm_stderr.take().ok_or("missing compositor log")?;
        std::thread::spawn(move || {
            for line in log.lines().map_while(std::result::Result::ok) {
                eprintln!("{line}");
            }
        });
        Ok(Self {
            session,
            bin,
            report,
            devices,
        })
    }

    fn probe(&mut self, group: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        let outcome = group(self);
        self.report.record(outcome)
    }

    fn wait(&self, what: &str, ready: impl Fn(&Scene) -> bool) -> Result<Scene> {
        scene::wait(&self.session, what, ready)
    }

    fn snapshot(&self) -> Result<Scene> {
        self.wait("snapshot", |_| true)
    }

    fn send(&self, key: &str) -> Result<()> {
        let combo = match key {
            "Ctrl+Alt+Delete" => "Ctrl+Alt+code111",
            "XF86AudioRaiseVolume" => "code115",
            "XF86AudioLowerVolume" => "code114",
            "XF86AudioMute" => "code113",
            "XF86AudioMicMute" => "code248",
            "XF86MonBrightnessUp" => "code225",
            "XF86MonBrightnessDown" => "code224",
            _ => key,
        };
        // With multiple layouts the seat derives Alt from the held key, since
        // right Alt can select a different level. A modifier mask alone is lost.
        let result = if combo.split('+').any(|part| part == "Alt") {
            self.session.send(&["down:code56", combo, "up:code56"])
        } else {
            self.session.send(&[combo])
        };
        result.map_err(|e| format!("{key}: {e}"))
    }

    fn check(&mut self, key: &str, what: &str, ready: impl Fn(&Scene) -> bool) -> Result<Scene> {
        let start = Instant::now();
        self.send(key)?;
        let after = self.wait(key, ready)?;
        self.report.observed(key, what, start)?;
        Ok(after)
    }

    fn mapped(&mut self, role: &str, start: Instant) -> Result<()> {
        let scene = self.wait(role, |s| s.visible.contains_key(role))?;
        self.report
            .app(role, start, scene.visible[role].0, scene.frame)
    }

    fn open(&mut self, key: &str, role: &str) -> Result<()> {
        let start = Instant::now();
        self.send(key)?;
        self.mapped(role, start)?;
        self.report.observed(key, role, start)
    }

    fn dismiss(&self, role: &str) -> Result<()> {
        self.send("Escape")?;
        self.wait(role, |s| !s.visible.contains_key(role)).map(drop)
    }
}

fn exercise(bin: &Path, report: &mut Evidence, terminal: bool) -> Result<()> {
    let (terminal_command, role) = if terminal {
        ("foot", "foot")
    } else {
        (
            "stilra-fakes wl-window terminal-fixture",
            "terminal-fixture",
        )
    };
    let config = format!("terminal = {terminal_command}\npanel = on\nkeyboard-layouts = us,de\n");
    let start = Instant::now();
    let mut desktop = Desktop::start(bin, report, &config)?;
    desktop.mapped("panel", start)?;
    desktop.probe(Desktop::apps)?;
    desktop.probe(Desktop::pickers)?;
    desktop.probe(Desktop::shell)?;
    desktop.probe(|test| test.windows(role))?;
    desktop.probe(Desktop::share)?;
    desktop.probe(Desktop::indicators)?;
    desktop.probe(Desktop::layout)?;
    desktop.probe(Desktop::notification)?;
    desktop.probe(Desktop::artifacts)?;
    desktop.probe(Desktop::exit)?;
    drop(desktop);

    for role in ["lock", "stilra-greeter"] {
        let result = locked(bin, report, role);
        report.record(result)?;
    }
    Ok(())
}

fn locked(bin: &Path, report: &mut Evidence, role: &str) -> Result<()> {
    let mut test = Desktop::start(bin, report, "")?;
    let start = Instant::now();
    if role == "lock" {
        test.send("Super+L")?;
    } else {
        test.session
            .spawn(&bin.join(role), &[] as &[&str], &[], QUIET)?;
    }
    let scene = test.wait(role, |s| s.lock != 0)?;
    test.report.app(role, start, scene.lock, scene.frame)?;
    if role == "lock" {
        test.report
            .observed("Super+L", "mapped lock surface, no authentication", start)?;
    }
    Ok(())
}

impl Desktop<'_> {
    fn exit(&mut self) -> Result<()> {
        let start = Instant::now();
        let trace = self.session.finish()?;
        if !trace.iter().any(|row| row == &["action", "exit"]) {
            return Err("missing WM exit action".into());
        }
        self.report
            .observed("Super+Shift+E", "clean WM exit and socket removal", start)?;
        Ok(())
    }
}

pub(super) fn run(bin: &Path, out: &Path, terminal: bool) -> Result<()> {
    let start = Instant::now();
    let _deadline = crate::external::deadline::Deadline::arm(90, "desktop coverage incomplete");
    let mut report = Evidence {
        errors: Vec::new(),
        bindings: scene::desktop_keys(),
        done: BTreeSet::new(),
        apps: BTreeSet::new(),
        output: fs::File::create(out.join("desktop.md")).map_err(|e| e.to_string())?,
    };
    report.line("## Desktop coverage in isolated headless sessions\n\nAn interrupted report without a completion line is incomplete.\n\n| Key | Action | Observed outcome | ms |\n|---|---|---|---:|")?;
    let result = exercise(bin, &mut report, terminal);
    report.record(result)?;
    let missing = report.missing();
    let elapsed = start.elapsed().as_secs_f64();
    report.line(&format!(
        "\nDesktop coverage in {elapsed:.2} s. {} of {} bindings, {} mapped roles.",
        report.done.len(),
        report.bindings.len(),
        report.apps.len()
    ))?;
    if !report.errors.is_empty() || !missing.is_empty() {
        let error = format!(
            "Incomplete desktop coverage. {} Unconfirmed: {}",
            report.errors.join(", "),
            missing.join(", ")
        );
        report.line(&error)?;
        return Err(error);
    }
    report.line("Fixture devices and private D-Bus only. Service prompts were cancelled. Authentication, power actions and physical devices were not exercised.")
}
