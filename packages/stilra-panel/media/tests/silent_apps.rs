//! The sound card's application list against a real PipeWire with WirePlumber: a level set for
//! a silent app is kept, read back after the list was closed, and heard first.
//!
//! Precondition: the programs below on PATH (the dev shell has them); otherwise the case
//! prints a skip and passes.

use panel_media::{Media, Running, volume_raw};
use std::{
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};
use stilra_sys::event::Poll;
use stilra_test::{KillOnDrop, Sandbox, Watchdog, needs, needs::check};

const PROGRAMS: &[&str] = &[
    "pipewire",
    "wireplumber",
    "pipewire-pulse",
    "pactl",
    "pacat",
];
const CASE: &str = "silent-apps";

fn command(sandbox: &Sandbox, program: &str, args: &[&str]) -> Command {
    let mut command = Command::new(program);
    sandbox.apply_xdg(&mut command);
    command
        .args(args)
        .env_remove("PULSE_SERVER")
        .env_remove("DBUS_SESSION_BUS_ADDRESS")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

/// Whether `command` succeeds within a second. `pactl` can wait forever on a server that is
/// still coming up, while a new one gets through.
fn succeeds(command: &mut Command) -> bool {
    let mut child = KillOnDrop::spawn(command).unwrap();

    for _ in 0..50 {
        if let Some(status) = child.try_wait().unwrap() {
            return status.success();
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    false
}

fn poll_until(what: &str, mut ready: impl FnMut() -> bool) {
    let _guard = Watchdog::start(what, Duration::from_secs(20));
    while !ready() {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Serves the panel's descriptors until `done`.
fn until(media: &mut Media, what: &str, done: impl Fn(&Media) -> bool) {
    let _guard = Watchdog::start(what, Duration::from_secs(20));
    while !done(media) {
        serve(media, 1_000);
    }
}

/// One round of the event loop. False when nothing came in time.
fn serve(media: &mut Media, timeout_ms: i32) -> bool {
    use std::os::fd::AsRawFd;

    let poll = Poll::new().unwrap();
    let mut fds = vec![];
    for source in media.fds() {
        let token = fds.len() as u64;
        poll.watch_service(source.fd, token, true, source.writable_interest, false)
            .unwrap();
        fds.push(source.fd.as_raw_fd());
    }
    let Some(token) = poll.wait_timeout(timeout_ms).unwrap() else {
        return false;
    };
    media.dispatch(fds[token as usize]);

    true
}

fn firefox() -> Vec<Running> {
    vec![Running {
        key: "firefox".into(),
        label: "Firefox".into(),
        names: vec!["firefox".into()],
        plays: true,
        ..Running::default()
    }]
}

fn percent(media: &Media) -> Option<u16> {
    media.apps().rows().first().and_then(|row| row.percent())
}

/// Whether the connection to the session manager is open. After the list was closed it stays
/// only until the last write is confirmed.
fn asks(media: &Media) -> bool {
    media.fds().any(|source| source.key >> 27 == 1)
}

fn open(media: &mut Media) {
    media.show_apps(true);
    media.set_running(firefox());
}

#[test]
fn a_silent_app_keeps_its_level_across_the_card_and_the_panel() {
    if PROGRAMS
        .iter()
        .any(|name| !needs(CASE, name, check::program(name)))
    {
        return;
    }
    let sandbox = Sandbox::new(CASE);
    let socket = |name: &str| -> PathBuf { sandbox.join("runtime").join(name) };
    let start = |program: &str, args: &[&str]| {
        KillOnDrop::spawn(&mut command(&sandbox, program, args)).unwrap()
    };
    let _pipewire = start("pipewire", &["-P", "{ module.x11.bell = false }"]);
    poll_until("pipewire", || socket("pipewire-0").exists());
    let _manager = start("wireplumber", &[]);
    let _pulse = start("pipewire-pulse", &[]);
    for args in [
        &["load-module", "module-null-sink", "sink_name=null"][..],
        &["set-default-sink", "null"],
    ] {
        poll_until("pactl", || succeeds(&mut command(&sandbox, "pactl", args)));
    }

    let connect = || {
        Media::connect(None, Some(&socket("pulse/native"))).with_session_at(socket("pipewire-0"))
    };
    let mut media = connect();
    until(&mut media, "the server", |media| media.audio().available);

    // Nobody knows the level at first; the session manager says it is full.
    open(&mut media);
    assert_eq!(percent(&media), None);
    until(&mut media, "the first reading", |media| {
        percent(media) == Some(100)
    });

    let id = media.apps().rows()[0].id;
    for level in [80, 50, 30] {
        media.set_app(id, Some(volume_raw(level)), None).unwrap();
    }
    media.set_app(id, None, Some(true)).unwrap();
    media.send_app_levels();
    // Closed at once, with the write still on its way.
    media.show_apps(false);
    until(&mut media, "the end of the write", |media| !asks(media));

    // Another panel, which knows nothing, reads what was kept.
    let mut fresh = connect();
    until(&mut fresh, "the server again", |media| {
        media.audio().available
    });
    open(&mut fresh);
    until(&mut fresh, "the kept level", |media| {
        percent(media) == Some(30)
    });
    assert!(fresh.apps().rows()[0].muted);
    let id = fresh.apps().rows()[0].id;
    fresh.set_app(id, None, Some(false)).unwrap();
    fresh.send_app_levels();
    while serve(&mut fresh, 300) {}

    let _player = start(
        "pacat",
        &[
            "--client-name=Firefox",
            "--property=application.name=Firefox",
            "/dev/zero",
        ],
    );
    until(&mut fresh, "the stream in the same row", |media| {
        media.apps().rows()[0].stream.is_some()
    });
    assert_eq!(fresh.apps().rows()[0].id, id);
    while serve(&mut fresh, 200) {
        assert_eq!(percent(&fresh), Some(30), "the slider does not jump");
    }
    assert!(!fresh.apps().rows()[0].muted);
}
