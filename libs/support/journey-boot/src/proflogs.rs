//! Tier-2 cases ported from `scripts/journey` for TC3 (logs, reload, notifications-mako) and
//! the helpers they share: fifo rendezvous with a process inside the sandbox (no polling, no
//! sleeps), evdev key taps on the compositor control, and the per-case runner behind
//! `journey-boot case NAME`.

use crate::control::Control;
use crate::host::Host;
use crate::session::{Desktop, Options};
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const STEP: Duration = Duration::from_secs(10);
const HOME: &str = "/home/journey";

pub const KEY_ENTER: u32 = 28;
pub const KEY_CTRL: u32 = 29;
pub const KEY_W: u32 = 17;
pub const KEY_DOWN: u32 = 108;

/// A case: name, the product fault it catches, the body.
pub struct Case {
    pub name: &'static str,
    pub risk: &'static str,
    pub run: fn(&Host, usize) -> io::Result<()>,
}

pub const CASES: &[Case] = &[
    crate::profkey::CASE,
    crate::profkey::SESSION,
    crate::mako::CASE,
    Case {
        name: "reload",
        risk: "a config change (override replace, managed symlink swap) is not applied live",
        run: reload,
    },
    Case {
        name: "logs",
        risk: "a handler Files opened loses its stderr once Files exits (log tied to the opener)",
        run: logs,
    },
];

/// Run `name` once in a fresh sandbox; return its wall time.
pub fn run(host: &Host, name: &str, index: usize) -> io::Result<Duration> {
    let case = CASES
        .iter()
        .find(|case| case.name == name)
        .ok_or_else(|| io::Error::other(format!("no tier-2 case {name}")))?;
    let started = Instant::now();
    (case.run)(host, index)?;

    Ok(started.elapsed())
}

/// Boot a case's desktop; on failure of `body`, append the logs to the error and tear down.
pub fn with_desktop<T>(
    host: &Host,
    options: &Options,
    prepare: impl FnOnce(&Desktop) -> io::Result<T>,
    body: impl FnOnce(&mut Desktop, T) -> io::Result<()>,
) -> io::Result<()> {
    let mut desktop = Desktop::prepare(host, options)?;
    let result = prepare(&desktop).and_then(|state| {
        desktop.start_session()?;
        body(&mut desktop, state)
    });

    if let Err(error) = result {
        let logs = format!(
            "{error}\n--- session-1.log\n{}\n--- wm.log\n{}",
            desktop.log_tail("session-1.log", 1500),
            desktop.log_tail("wm.log", 2500),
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

/// A named pipe the harness and a sandbox process rendezvous on.
pub struct Fifo(PathBuf);

impl Fifo {
    pub fn create(path: &Path) -> io::Result<Self> {
        let status = Command::new("mkfifo").arg(path).status()?;

        if !status.success() {
            return Err(io::Error::other(format!("mkfifo {}", path.display())));
        }

        Ok(Self(path.to_owned()))
    }

    /// Block until the other side writes; its text. Fails after `STEP`.
    pub fn read(&self) -> io::Result<String> {
        let path = self.0.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let mut text = String::new();
            let result = fs::File::open(path).and_then(|mut file| file.read_to_string(&mut text));
            let _ = sender.send(result.map(|_| text));
        });

        receiver
            .recv_timeout(STEP)
            .map_err(|_| io::Error::other(format!("nothing written to {}", self.0.display())))?
    }

    /// Block until the other side reads, then write `text`. Fails after `STEP`.
    pub fn write(&self, text: &str) -> io::Result<()> {
        let path = self.0.clone();
        let text = text.to_owned();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = fs::OpenOptions::new()
                .write(true)
                .open(path)
                .and_then(|mut file| file.write_all(text.as_bytes()));
            let _ = sender.send(result);
        });

        receiver
            .recv_timeout(STEP)
            .map_err(|_| io::Error::other(format!("nobody read {}", self.0.display())))?
    }
}

/// An executable script in the case home (visible at `/home/journey/NAME`).
pub fn script(desktop: &Desktop, name: &str, body: &str) -> io::Result<()> {
    let path = desktop.dir.home.join(name);
    fs::write(&path, body)?;

    fs::set_permissions(&path, fs::Permissions::from_mode(0o700))
}

/// Press and release `keys` in order, modifiers held around the last key.
pub fn chord(control: &mut Control, keys: &[u32]) -> io::Result<()> {
    for key in keys {
        control.key(*key, true)?;
    }

    for key in keys.iter().rev() {
        control.key(*key, false)?;
    }

    Ok(())
}

/// Wait until no process named `comm` is left in the sandbox. The kernel offers no exit event
/// to the harness for a process the compositor started; re-check on a 2 ms tick.
pub fn wait_gone(desktop: &Desktop, comm: &str) -> io::Result<()> {
    let deadline = Instant::now() + STEP;

    while !desktop.processes(comm).is_empty() {
        if Instant::now() > deadline {
            return Err(io::Error::other(format!("{comm} did not exit")));
        }

        thread::sleep(Duration::from_millis(2));
    }

    Ok(())
}

const GLOBS: &str = "100:application/x-journey-stderr:*.journey-log\n";
const ENTRY: &str = "[Desktop Entry]\nType=Application\nName=Journey stderr\n\
Exec=/home/journey/journey-stderr %f\nMimeType=application/x-journey-stderr;\n";
const HANDLER: &str = "#!/bin/sh\necho up > /home/journey/ready\n\
read -r line < /home/journey/gate\nprintf '%s\\n' \"$line\" >&2\necho done > /home/journey/done\n";

/// logs: Files hands a file to a MIME handler and exits before the handler writes stderr; the
/// line must still reach `state/stilra/logs/apps/journey-stderr.log` (the app log file is opened
/// by the launcher but must outlive it).
fn logs(host: &Host, index: usize) -> io::Result<()> {
    let options = Options {
        name: format!("logs-{index}"),
        config: format!("app files {{\n start = files {HOME}/folder\n}}\n"),
        desktop_entries: vec!["packages/file-manager/files/data/files.desktop".into()],
        env: Vec::new(),
    };

    let marker = "journey stderr after Files exited";

    with_desktop(
        host,
        &options,
        |desktop| {
            let home = &desktop.dir.home;
            fs::create_dir_all(home.join("folder"))?;
            fs::write(home.join("folder/test.journey-log"), "")?;
            fs::write(home.join("data/applications/journey-stderr.desktop"), ENTRY)?;
            fs::create_dir_all(home.join("data/mime"))?;
            fs::write(home.join("data/mime/globs2"), GLOBS)?;
            fs::write(
                home.join("config/mimeapps.list"),
                "[Default Applications]\napplication/x-journey-stderr=journey-stderr.desktop;\n",
            )?;
            script(desktop, "journey-stderr", HANDLER)?;

            Ok([
                Fifo::create(&home.join("ready"))?,
                Fifo::create(&home.join("gate"))?,
                Fifo::create(&home.join("done"))?,
            ])
        },
        |desktop, [ready, gate, done]| {
            let control = desktop.control();
            control.wait_windows(STEP, |windows| {
                windows.iter().any(|window| window.app_id == "files")
            })?;
            chord(control, &[KEY_DOWN])?;
            chord(control, &[KEY_ENTER])?;
            ready.read()?;
            chord(control, &[KEY_CTRL, KEY_W])?;
            control.wait_windows(STEP, |windows| {
                !windows.iter().any(|window| window.app_id == "files")
            })?;
            wait_gone(desktop, "files")?;
            gate.write(&format!("{marker}\n"))?;
            done.read()?;
            let log = fs::read_to_string(
                desktop
                    .dir
                    .home
                    .join("state/stilra/logs/apps/journey-stderr.log"),
            )
            .map_err(|error| io::Error::other(format!("no handler app log: {error}")))?;

            if !log.contains(marker) {
                return Err(io::Error::other(format!(
                    "handler stderr after Files exited was lost: {log:?}"
                )));
            }

            Ok(())
        },
    )
}

pub const KEY_SUPER: u32 = 125;
pub const KEY_SPACE: u32 = 57;
pub const KEY_ALT: u32 = 56;
pub const KEY_F4: u32 = 62;

/// RGB at (120, 120) of the last composited frame (bare wallpaper, as the Python case
/// samples); `None` before the first frame.
pub fn pixel(control: &mut Control) -> io::Result<Option<[u8; 3]>> {
    let frame = control.frame()?;
    let at = 120 * frame.stride as usize + 120 * 4;

    // XRGB8888, little endian: B, G, R, X.
    Ok(frame.pixels.get(at..at + 4).map(|b| [b[2], b[1], b[0]]))
}

/// Wait until the desktop at (120, 120) is `rgb`. The compositor has no colour event: re-read the
/// composited frame on a 10 ms tick, `STEP` at most.
pub fn until_color(control: &mut Control, what: &str, rgb: [u8; 3]) -> io::Result<()> {
    let deadline = Instant::now() + STEP;

    loop {
        let seen = pixel(control)?;

        if seen == Some(rgb) {
            return Ok(());
        }

        if Instant::now() > deadline {
            return Err(io::Error::other(format!(
                "{what}: desktop stayed {seen:?}, expected {rgb:?}"
            )));
        }

        thread::sleep(Duration::from_millis(10));
    }
}

fn wallpaper(color: &str) -> String {
    format!(
        "wallpaper {{\n path = {HOME}/blue.ppm\n mode = fill\n color = {color}\n}}\n\
         launcher = files\n"
    )
}

fn has_window(control: &mut Control, app_id: &str, present: bool) -> io::Result<()> {
    control
        .wait_windows(STEP, |windows| {
            windows.iter().any(|window| window.app_id == app_id) == present
        })
        .map(|_| ())
}

/// reload: the config watch applies atomic replacement of a writable override and a swap of the
/// managed generation symlink; `config.managed` beats an old generated `config` (managed
/// launcher, managed wallpaper) and the override keeps its key across a new generation.
fn reload(host: &Host, index: usize) -> io::Result<()> {
    let options = Options {
        name: format!("reload-{index}"),
        config: String::new(),
        desktop_entries: Vec::new(),
        env: Vec::new(),
    };

    with_desktop(
        host,
        &options,
        |desktop| {
            let home = &desktop.dir.home;
            let mut ppm = b"P6\n2 1\n255\n".to_vec();
            ppm.extend([34, 96, 142, 34, 96, 142]);
            fs::write(home.join("blue.ppm"), ppm)?;
            let baseline = Command::new(host.binaries.join("wm"))
                .arg("--default-config")
                .output()?;
            let mut baseline = String::from_utf8_lossy(&baseline.stdout).into_owned();
            baseline +=
                &fs::read_to_string(host.repo.join("packages/wm/wm-wallpaper/src/default.conf"))?;
            let config = home.join("config/stilra");
            let managed = home.join("managed-generation");
            fs::write(&managed, wallpaper("#be3024"))?;
            fs::set_permissions(&managed, fs::Permissions::from_mode(0o444))?;
            std::os::unix::fs::symlink(
                format!("{HOME}/managed-generation"),
                config.join("config.managed"),
            )?;
            fs::write(config.join("config.embedded"), &baseline)?;
            fs::write(config.join("config"), baseline + "\nlauncher = lookapp\n")
        },
        |desktop, ()| {
            let home = desktop.dir.home.clone();
            let config = home.join("config/stilra");
            let control = desktop.control();
            until_color(control, "managed wallpaper", [34, 96, 142])?;
            chord(control, &[KEY_SUPER, KEY_SPACE])?;
            has_window(control, "files", true)?;
            chord(control, &[KEY_ALT, KEY_F4])?;
            has_window(control, "files", false)?;
            fs::write(
                config.join("override.tmp"),
                "wallpaper {\n mode = solid\n}\n",
            )?;
            fs::rename(config.join("override.tmp"), config.join("config.local"))?;
            until_color(control, "writable override", [190, 48, 36])?;
            let next = home.join("managed-generation-next");
            fs::write(&next, wallpaper("#246c36"))?;
            fs::set_permissions(&next, fs::Permissions::from_mode(0o444))?;
            std::os::unix::fs::symlink(
                format!("{HOME}/managed-generation-next"),
                config.join("managed.tmp"),
            )?;
            fs::rename(config.join("managed.tmp"), config.join("config.managed"))?;

            until_color(
                control,
                "new managed generation under the override",
                [36, 108, 54],
            )
        },
    )
}
