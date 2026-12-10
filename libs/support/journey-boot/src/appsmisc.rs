//! Group D tier-2 cases: apps the compositor itself starts in a booted session.
//!
//! `terminal` protects `docs/behavior/behavior-session.md` (session environment) and the
//! `terminal` / `spawn` config rules: Super+Return starts the configured terminal with the
//! session's environment (shell, cursor theme and size, PATH, the user's shell profile), a typed
//! command runs and its output is drawn, and `spawn foot -a NAME` keybinds keep their app id.
//! Tier 1 cannot prove it: the compositor's own spawns need a real session environment.

use crate::control::{Control, Frame};
use crate::host::{CaseDir, Host};
use crate::sandbox;
use crate::session::{Desktop, Options};
use std::io::{self, Read};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const SUPER: u32 = 125;
const RETURN: u32 = 28;
const F8: u32 = 66;
const F9: u32 = 67;
const WAIT: Duration = Duration::from_secs(15);
/// Virtual time one wait step gives the session.
const STEP: u64 = 8_000_000;
/// evdev codes of `a..z`.
const LETTERS: [u32; 26] = [
    30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47, 17, 45,
    21, 44,
];

/// The cases of this module by name.
pub const CASES: &[(&str, Case)] = &[("terminal", terminal)];

/// One run of a case against a prepared host; `usize` is the run index.
pub type Case = fn(&Host, usize) -> io::Result<()>;

fn tap(control: &mut Control, modifiers: &[u32], key: u32) -> io::Result<()> {
    for code in modifiers.iter().chain([&key]) {
        control.key(*code, true)?;
    }

    for code in [&key].into_iter().chain(modifiers.iter().rev()) {
        control.key(*code, false)?;
    }

    Ok(())
}

fn type_text(control: &mut Control, text: &str) -> io::Result<()> {
    for letter in text.bytes() {
        tap(control, &[], LETTERS[usize::from(letter - b'a')])?;
    }

    Ok(())
}

/// Pixels whose green clearly leads red and blue: the typed command's output stripe.
fn green(frame: &Frame) -> usize {
    frame
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|bgrx| u16::from(bgrx[1]) > u16::from(bgrx[0].max(bgrx[2])) + 60)
        .count()
}

/// Waits for a window of `app_id` (case-insensitive) in the session.
fn window(desktop: &mut Desktop, app_id: &str) -> io::Result<u32> {
    let windows = desktop.control().wait_windows(WAIT, |windows| {
        windows
            .iter()
            .any(|window| window.app_id.eq_ignore_ascii_case(app_id))
    })?;

    Ok(windows
        .iter()
        .find(|window| window.app_id.eq_ignore_ascii_case(app_id))
        .expect("waited for it")
        .id)
}

/// The first line-set written to the fifo `path` by the proof command.
fn read_fifo(path: &std::path::Path) -> mpsc::Receiver<io::Result<String>> {
    let (sender, receiver) = mpsc::channel();
    let path = path.to_owned();
    std::thread::spawn(move || {
        let mut text = String::new();
        let result = std::fs::File::open(&path).and_then(|mut file| file.read_to_string(&mut text));
        let _ = sender.send(result.map(|_| text));
    });

    receiver
}

fn mkfifo(path: &std::path::Path) -> io::Result<()> {
    let status = std::process::Command::new("mkfifo").arg(path).status()?;

    status
        .success()
        .then_some(())
        .ok_or_else(|| io::Error::other("mkfifo failed"))
}

fn setup(dir: &CaseDir) -> io::Result<std::path::PathBuf> {
    let fifo = dir.home.join("terminal-env.fifo");
    mkfifo(&fifo)?;
    // Alacritty starts an interactive non-login shell: bash reads ~/.bashrc.
    std::fs::write(
        dir.home.join(".bashrc"),
        "export JOURNEY_PROFILE=journey-profile\nPS1='$ '\n",
    )?;
    dir.shim(
        "journeyproof",
        "#!/bin/sh\nprintenv SHELL XCURSOR_THEME XCURSOR_SIZE PATH JOURNEY_PROFILE \
         > \"$HOME/terminal-env.fifo\"\n\
         printf '\\033[48;2;8;232;29m    journey output    \\033[0m\\n'\n",
    )?;

    Ok(fifo)
}

/// The login shell of `user` in the sandbox's passwd (bound read-only from the host).
fn account_shell(user: &str) -> Option<String> {
    std::fs::read_to_string("/etc/passwd")
        .ok()?
        .lines()
        .find_map(|line| {
            let mut fields = line.split(':');

            (fields.next()? == user).then(|| fields.nth(5).map(str::to_owned))?
        })
}

fn steps(desktop: &mut Desktop, host: &Host, fifo: &std::path::Path) -> io::Result<()> {
    desktop.start_session()?;
    let proof = read_fifo(fifo);
    let baseline = green(&desktop.control().frame()?);

    tap(desktop.control(), &[SUPER], RETURN)?;
    let terminal = window(desktop, "alacritty")?;
    desktop.control().focus(terminal)?;
    type_text(desktop.control(), "journeyproof")?;
    tap(desktop.control(), &[], RETURN)?;

    let env = proof
        .recv_timeout(WAIT)
        .map_err(|_| io::Error::other("the typed command never ran in the terminal"))??;
    let path = sandbox::environment(host, &[])
        .into_iter()
        .find(|(key, _)| key == "PATH")
        .map(|(_, value)| value.to_string_lossy().into_owned())
        .unwrap_or_default();
    let shell = account_shell(&host.user).unwrap_or_default();
    let expected = [
        shell.as_str(),
        "Sunity-cursors",
        "24",
        path.as_str(),
        "journey-profile",
    ];
    let actual: Vec<&str> = env.lines().collect();

    if actual != expected {
        return Err(io::Error::other(format!(
            "terminal environment {actual:?}, expected {expected:?}"
        )));
    }

    // The output stripe appears once the compositor drew the terminal's next frame.
    let deadline = Instant::now() + WAIT;

    loop {
        let frame = desktop.control().frame()?;
        let seen = green(&frame);

        if seen >= baseline + 100 {
            break;
        }

        if Instant::now() > deadline {
            let windows = desktop.control().windows()?;
            std::fs::write(desktop.dir.logs.join("last-frame.xrgb"), &frame.pixels)?;

            return Err(io::Error::other(format!(
                "no green output drawn: {seen} green pixels (baseline {baseline}), frame {}x{} \
                 stride {}, windows {windows:?}",
                frame.width, frame.height, frame.stride
            )));
        }

        desktop.control().advance_clock(STEP)?;
    }

    // Two foot keybinds keep their own app ids.
    tap(desktop.control(), &[SUPER], F8)?;
    window(desktop, "foot-first")?;
    tap(desktop.control(), &[SUPER], F9)?;
    window(desktop, "foot-second")?;

    Ok(())
}

pub fn terminal(host: &Host, index: usize) -> io::Result<()> {
    let options = Options {
        name: format!("terminal-{index}"),
        // The sandbox has no /bin/bash: the terminal starts the Nix bash, while the session's
        // SHELL still comes from the account (passwd) as on a real login.
        config: format!(
            "terminal = alacritty -e {shell} -i\nkeybinds {{\n \
             Mod+F8 = spawn foot -a foot-first {shell}\n \
             Mod+F9 = spawn foot -a foot-second {shell}\n}}\n",
            shell = host.shell.display()
        ),
        desktop_entries: Vec::new(),
        env: Vec::new(),
    };

    let mut desktop = Desktop::prepare(host, &options)?;
    let fifo = setup(&desktop.dir)?;

    if let Err(error) = steps(&mut desktop, host, &fifo) {
        let logs = format!(
            "{error}\n--- session-1.log\n{}\n--- wm.log\n{}\n--- alacritty.log\n{}",
            desktop.log_tail("session-1.log", 1500),
            desktop.log_tail("wm.log", 2500),
            desktop.log_tail("apps/alacritty.log", 1500),
        );
        let _ = desktop.teardown();

        return Err(io::Error::new(error.kind(), logs));
    }

    let leftovers = desktop.teardown()?.len();

    if leftovers != 0 {
        return Err(io::Error::other(format!(
            "{leftovers} processes outlived the sandbox"
        )));
    }

    Ok(())
}

/// Runs case `name` once; its wall time.
pub fn run(host: &Host, name: &str, index: usize) -> io::Result<Duration> {
    let case = CASES
        .iter()
        .find(|(case, _)| *case == name)
        .ok_or_else(|| io::Error::other(format!("no appsmisc case {name}")))?;
    let started = Instant::now();
    (case.1)(host, index)?;

    Ok(started.elapsed())
}
