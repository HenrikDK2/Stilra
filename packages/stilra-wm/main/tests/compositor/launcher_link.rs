//! Autostarted programs wait until the session launcher has imported the environment: a
//! service that one of them activates would otherwise start without the display.
use std::{
    io::{BufRead, BufReader, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};
use stilra_test::{KillOnDrop, Sandbox};

struct Session {
    _compositor: KillOnDrop,
    link: UnixStream,
    started: PathBuf,
    _sandbox: Sandbox,
}

impl Session {
    /// A compositor that has just told its launcher that it is ready.
    fn ready(label: &str) -> Self {
        Self::ready_with(label, |_| {})
    }

    fn ready_with(label: &str, configure: impl FnOnce(&mut Command)) -> Self {
        let sandbox = Sandbox::new(label);
        let started = sandbox.join("started");
        let config = sandbox.join("wm.conf");
        let text = format!("app probe {{\n start = touch {}\n}}\n", started.display());
        std::fs::write(&config, text).unwrap();
        let (link, stdin) = UnixStream::pair().unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_stilra-wm"));
        sandbox.apply_xdg(&mut command);
        command
            .args(["--backend", "headless", "--socket", "wm-test"])
            .args(["--size", "320x240", "--config"])
            .arg(config)
            .env("STILRA_SESSION_READY", "1")
            .env("WM_TEST_COMPANIONS", "off")
            .env("WM_TEST_IDLE", "off")
            .env("WM_PORTAL", "")
            .env("VK_LOADER_LAYERS_DISABLE", "*")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("DISPLAY")
            .stdin(OwnedFd::from(stdin));
        configure(&mut command);
        let compositor = KillOnDrop::spawn(&mut command).unwrap();
        // The command holds the other end of the link.
        drop(command);
        let mut message = String::new();
        link.set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        BufReader::new(&link).read_line(&mut message).unwrap();
        assert!(message.ends_with('\n'), "{message:?}");

        Self {
            _compositor: compositor,
            link,
            started,
            _sandbox: sandbox,
        }
    }

    fn starts_within(&self, limit: Duration) -> bool {
        let end = Instant::now() + limit;

        while !self.started.exists() {
            if Instant::now() > end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }

        true
    }
}

#[test]
fn programs_start_once_the_launcher_answers() {
    let mut session = Session::ready("launcher-answers");
    assert!(
        !session.starts_within(Duration::from_millis(400)),
        "started before the environment was imported"
    );
    session.link.write_all(b"\n").unwrap();
    assert!(session.starts_within(Duration::from_secs(5)));
}

#[test]
fn programs_start_when_the_launcher_is_gone() {
    let session = Session::ready("launcher-gone");
    session.link.shutdown(std::net::Shutdown::Both).unwrap();
    assert!(session.starts_within(Duration::from_secs(5)));
}

#[test]
fn programs_start_although_the_launcher_never_answers() {
    let session = Session::ready_with("launcher-silent", |command| {
        command.env("WM_TEST_TIME_SCALE", "20");
    });
    assert!(session.starts_within(Duration::from_secs(20)));
}
