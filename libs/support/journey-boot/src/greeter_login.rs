//! Greeter login: the real greeter compositor (`wm --greeter stilra-greeter`) takes typed
//! credentials, greetd starts `stilra-session`, and the session boots its autostart.
//!
//! Protects `docs/usage/session.md` (greeter login through greetd, the built-in
//! Stilra session) and the greeter-to-session handoff; ported from the boot half of the Python
//! `greeter-login` case (`greeter_cases.py` `login`). Tier 1 cannot prove it: the greeter runs
//! under its own compositor process and hands over to a second one.
//!
//! Event-driven: the greeter prints `drawn` (inherited wm stdout) once painted, the private
//! greetd (`stilra_fakes::greetd`) answers on its own thread, the greeter compositor's exit is
//! an agent event, and the session's Files window appears through `windows_changed`.

use crate::agent_client::Exit;
use crate::host::Host;
use crate::session::{Desktop, Options};
use std::fs;
use std::io::{self, Write};
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};
use stilra_fakes::greetd::{Greetd, Reply, Request};

const CONFIG: &str = "app files {\n start = stilra-files\n}\n";
const WAIT: Duration = Duration::from_secs(10);
/// The system layout: a login screen that ignores it reads the password as `kd;k`.
const LAYOUT: &str = "us(dvorak)";
/// Typed as `greeter_cases.py` does: a letter, Shift+Home (select it), then `test` and Enter.
const KEY_X: u32 = 45;
const KEY_LEFTSHIFT: u32 = 42;
const KEY_HOME: u32 = 102;
const PASSWORD: [u32; 4] = [37, 32, 39, 37];
const KEY_ENTER: u32 = 28;
const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;

/// Wall time of one run by phase.
#[derive(Debug, Default, Clone, Copy)]
pub struct Run {
    pub total: Duration,
    pub greeter: Duration,
    pub login: Duration,
    pub session: Duration,
}

/// One greetd conversation: password prompt, `test` accepted, then `start_session`.
fn greetd(greetd: &Greetd, user: &str) -> io::Result<Request> {
    let mut conversation = greetd.accept()?;
    conversation.set_timeout(WAIT)?;
    let create = conversation.exchange("create_session", &Reply::password_prompt())?;

    if create.username.as_deref() != Some(user) {
        return Err(io::Error::other(format!(
            "greeter logged in {:?}, not {user}",
            create.username
        )));
    }

    let answer = conversation.exchange("post_auth_message_response", &Reply::Success)?;

    if answer.response != Some(Some("test".into())) {
        return Err(io::Error::other(format!(
            "greeter answered {:?}, not the typed password",
            answer.response
        )));
    }

    conversation.exchange("start_session", &Reply::Success)
}

/// One evdev key transition and its sync report, as `struct input_event` (64-bit time).
fn key(keyboard: &mut fs::File, code: u32, pressed: bool) -> io::Result<()> {
    let mut bytes = Vec::with_capacity(48);

    for (kind, code, value) in [(EV_KEY, code as u16, i32::from(pressed)), (EV_SYN, 0, 0)] {
        bytes.extend(1i64.to_le_bytes());
        bytes.extend(0i64.to_le_bytes());
        bytes.extend(kind.to_le_bytes());
        bytes.extend(code.to_le_bytes());
        bytes.extend(value.to_le_bytes());
    }

    keyboard.write_all(&bytes)
}

fn tap(keyboard: &mut fs::File, code: u32) -> io::Result<()> {
    key(keyboard, code, true)?;
    key(keyboard, code, false)
}

fn steps(desktop: &mut Desktop, host: &Host, run: &mut Run) -> io::Result<()> {
    let socket = desktop.dir.runtime.join("greetd");
    let listener = Greetd::bind(&socket)?;
    let user = host.user.clone();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(greetd(&listener, &user));
    });

    let fifo = desktop.dir.runtime.join("keyboard");
    let made = Command::new("mkfifo")
        .arg("-m")
        .arg("600")
        .arg(&fifo)
        .status()?;

    if !made.success() {
        return Err(io::Error::other(format!(
            "mkfifo {}: {made}",
            fifo.display()
        )));
    }

    let started = Instant::now();
    let runtime = crate::flags::runtime_dir(host.uid);
    let inside = format!("{runtime}/greetd");
    let evdev = format!("keyboard:greeter:{runtime}/keyboard");
    desktop.start_greeter(&[
        ("GREETD_SOCK", &inside),
        ("STILRA_GREETER_USERS", &host.user),
        ("WM_TEST_EVDEV", &evdev),
        ("XKB_DEFAULT_LAYOUT", LAYOUT),
    ])?;
    desktop.wait_line("greeter", "drawn", WAIT)?;
    run.greeter = started.elapsed();

    let login = Instant::now();
    // wm holds the read end open since startup: this open does not block.
    let mut keyboard = fs::OpenOptions::new().write(true).open(&fifo)?;
    tap(&mut keyboard, KEY_X)?;
    key(&mut keyboard, KEY_LEFTSHIFT, true)?;
    tap(&mut keyboard, KEY_HOME)?;
    key(&mut keyboard, KEY_LEFTSHIFT, false)?;

    for code in PASSWORD.into_iter().chain([KEY_ENTER]) {
        tap(&mut keyboard, code)?;
    }

    let request = receiver
        .recv_timeout(WAIT)
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "greetd saw no login"))??;

    // The command is shell words (greetd runs it through a shell): `'stilra-session'`.
    let command: Vec<&str> = request
        .cmd
        .iter()
        .map(|word| {
            word.strip_prefix('\'')
                .and_then(|word| word.strip_suffix('\''))
                .unwrap_or(word)
        })
        .collect();

    if command != ["stilra-session"] {
        return Err(io::Error::other(format!(
            "greeter started {:?}, not stilra-session",
            request.cmd
        )));
    }

    // The session environment greetd adds: a Wayland session of the `wm` desktop.
    for wanted in ["XDG_SESSION_TYPE=wayland", "XDG_CURRENT_DESKTOP=wm"] {
        if !request.env.iter().any(|entry| entry == wanted) {
            return Err(io::Error::other(format!(
                "start_session env {:?} lacks {wanted}",
                request.env
            )));
        }
    }

    let exit = desktop.greeter_exit(WAIT)?;

    if exit != Exit::Code(0) {
        return Err(io::Error::other(format!(
            "greeter compositor ended {exit:?} after start_session, expected 0"
        )));
    }

    run.login = login.elapsed();

    // greetd's part: run the requested session.
    let session = Instant::now();
    desktop.start_session()?;
    let windows = desktop.control().wait_windows(WAIT, |windows| {
        windows
            .iter()
            .any(|window| window.app_id == "files" && window.focused)
    })?;
    let files = windows
        .iter()
        .filter(|window| window.app_id == "files")
        .count();

    if files != 1 {
        return Err(io::Error::other(format!(
            "{files} Files windows after login, expected 1"
        )));
    }

    run.session = session.elapsed();

    activation_checks(desktop)
}

/// The session exported its environment to D-Bus activation and started its systemd target
/// (`x11_login_cases.py`): the sandbox shims record both calls in `$HOME/activation`.
fn activation_checks(desktop: &Desktop) -> io::Result<()> {
    let text = fs::read_to_string(desktop.dir.home.join("activation")).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let exported = lines
        .first()
        .is_some_and(|line| line.starts_with("dbus-update-activation-environment --systemd "));

    if !exported || lines[1..] != ["systemctl --user start stilra-session.target"] {
        return Err(io::Error::other(format!(
            "session activation calls {lines:?}, expected the environment export then \
             `systemctl --user start stilra-session.target`"
        )));
    }

    Ok(())
}

/// One greeter login in a fresh sandbox.
pub fn run(host: &Host, index: usize) -> io::Result<Run> {
    let started = Instant::now();
    let options = Options {
        name: format!("greeter-login-{index}"),
        config: CONFIG.into(),
        desktop_entries: vec!["packages/stilra-files/main/data/files.desktop".into()],
        env: Vec::new(),
    };

    let mut desktop = Desktop::prepare(host, &options)?;
    let mut run = Run::default();

    if let Err(error) = steps(&mut desktop, host, &mut run) {
        let logs = format!(
            "{error}\n--- greeter.log\n{}\n--- stilra-greeter.log\n{}",
            desktop.log_tail("greeter.log", 2000),
            desktop.log_tail("stilra-greeter.log", 1500),
        );
        let _ = desktop.teardown();
        return Err(io::Error::new(error.kind(), logs));
    }

    let leftovers = desktop.teardown()?.len();
    run.total = started.elapsed();

    if leftovers != 0 {
        return Err(io::Error::other(format!(
            "{leftovers} processes outlived the sandbox"
        )));
    }

    Ok(run)
}
