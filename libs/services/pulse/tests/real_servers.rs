//! The level of a silent application against the real sound servers: the first samples of its
//! first stream already have it.
//!
//! Each case starts a private server with a null sink, sets a level for an application that has
//! no stream, then lets `pacat` play a constant signal under that name while `parec` records
//! the sink. A loud first buffer shows up as a loud sample.
//!
//! Precondition: the programs of [`Kind::programs`] on PATH (the dev shell has them);
//! otherwise the case prints `skipped:` and passes.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use stilra_pulse::{Audio, AudioCommand, Client, Endpoint, Identity, Kept, volume_raw};
use stilra_sys::event::wait_readable;
use stilra_test::{KillOnDrop, Sandbox, Watchdog, needs, needs::check, wait_ready};

/// Amplitude of the played signal and of the same signal at 30 % (the cube of 0.3).
const LOUD: i16 = 16_000;
const AT_THIRTY: i16 = 432;
const SIGNAL: &str = "signal.raw";
/// Rounding and dither of the resampler.
const SLACK: i16 = 40;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    PulseAudio,
    PipeWire { restore: bool },
}

impl Kind {
    fn programs(self) -> &'static [&'static str] {
        match self {
            Self::PulseAudio => &["pulseaudio", "pacat", "pactl"],
            Self::PipeWire { .. } => &[
                "pipewire",
                "pipewire-pulse",
                "wireplumber",
                "pacat",
                "pactl",
            ],
        }
    }
}

/// A private sound server. Fields drop in order, players and servers before their directory.
struct Server {
    _daemons: Vec<KillOnDrop>,
    sandbox: Sandbox,
}

impl Server {
    fn start(kind: Kind, label: &str) -> Option<Self> {
        for program in kind.programs() {
            if !needs(label, program, check::program(program)) {
                return None;
            }
        }

        let sandbox = Sandbox::new(label);
        let seconds = LOUD.to_le_bytes().repeat(48_000 * 2 * 20);
        fs::write(sandbox.join(SIGNAL), seconds).unwrap();
        let mut server = Self {
            _daemons: vec![],
            sandbox,
        };

        match kind {
            Kind::PulseAudio => server.daemon(
                "pulseaudio",
                &[
                    "-n",
                    "--daemonize=no",
                    "--exit-idle-time=-1",
                    "--use-pid-file=no",
                    "-L",
                    "module-stream-restore",
                    "-L",
                    "module-null-sink sink_name=null",
                    // The cookie lies in the private home, which this process does not read.
                    "-L",
                    "module-native-protocol-unix auth-anonymous=1",
                ],
            ),
            Kind::PipeWire { restore } => {
                let dir = server
                    .sandbox
                    .create_dir("config/wireplumber/wireplumber.conf.d");
                fs::write(
                    dir.join("restore.conf"),
                    format!("wireplumber.settings = {{ node.stream.restore-props = {restore} }}"),
                )
                .unwrap();
                server.daemon("pipewire", &["-P", "{ module.x11.bell = false }"]);
                server.appears("pipewire-0");
                server.daemon("wireplumber", &[]);
                server.daemon("pipewire-pulse", &[]);
            }
        }
        server.appears("pulse/native");

        if kind != Kind::PulseAudio {
            server.pactl(&["load-module", "module-null-sink", "sink_name=null"]);
            server.pactl(&["set-default-sink", "null"]);
        }

        Some(server)
    }

    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        self.sandbox.apply_xdg(&mut command);
        command
            .env("HOME", self.sandbox.path())
            .env_remove("PULSE_SERVER")
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    fn daemon(&mut self, program: &str, args: &[&str]) {
        let child = KillOnDrop::spawn(self.command(program).args(args)).unwrap();
        self._daemons.push(child);
    }

    fn runtime(&self) -> PathBuf {
        self.sandbox.join("runtime")
    }

    fn appears(&self, socket: &str) {
        let path = self.runtime().join(socket);
        poll_until("the server socket", || path.exists());
    }

    fn pactl(&self, args: &[&str]) {
        poll_until("pactl", || {
            self.command("pactl").args(args).status().unwrap().success()
        });
    }

    /// Plays the constant signal as `app` until dropped.
    fn play(&self, app: &str, channels: u8) -> KillOnDrop {
        KillOnDrop::spawn(
            self.command("pacat")
                .args(["--playback", "--raw", "--rate=48000"])
                .arg(format!("--channels={channels}"))
                .args(["--format=s16le", "--latency-msec=20"])
                .arg(format!("--client-name={app}"))
                .arg(format!("--property=application.name={app}"))
                .arg(self.sandbox.join(SIGNAL)),
        )
        .unwrap()
    }

    fn record(&self, file: &Path) -> KillOnDrop {
        KillOnDrop::spawn(
            self.command("pacat")
                .args(["--record", "--raw", "--rate=48000", "--channels=2"])
                .args([
                    "--format=s16le",
                    "--latency-msec=20",
                    "--device=null.monitor",
                ])
                .arg(file),
        )
        .unwrap()
    }
}

fn poll_until(what: &str, mut ready: impl FnMut() -> bool) {
    let _guard = Watchdog::start(what, std::time::Duration::from_secs(20));
    while !ready() {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Serves the client until `done`.
fn until(client: &mut Client, done: impl Fn(&Audio) -> bool) {
    let _guard = Watchdog::start("a sound server state", std::time::Duration::from_secs(20));
    while !(client.snapshot.available && done(&client.snapshot)) {
        wait_ready(client.fd(), client.wants_write());
        client.dispatch().unwrap();
    }
}

fn stream<'a>(audio: &'a Audio, app: &str) -> Option<&'a Endpoint> {
    audio
        .streams
        .iter()
        .find(|stream| stream.app.name.as_deref() == Some(app))
}

fn identity(app: &str) -> Identity {
    Identity {
        name: Some(app.into()),
        entry: Some(format!("sink-input-by-application-name:{app}")),
        ..Identity::default()
    }
}

fn samples(file: &Path) -> Vec<i16> {
    let bytes = fs::read(file).unwrap_or_default();
    let (pairs, _) = bytes.as_chunks::<2>();

    pairs.iter().map(|pair| i16::from_le_bytes(*pair)).collect()
}

/// What the first stream of `app` sounds like.
fn first_stream(server: &Server, app: &str) -> Vec<i16> {
    let file = server.sandbox.join(app);
    let _recorder = server.record(&file);
    poll_until("the recording to run", || samples(&file).len() > 4_800);
    let _player = server.play(app, 2);
    poll_until("half a second of sound", || {
        samples(&file).iter().filter(|level| **level > 20).count() > 48_000
    });

    samples(&file)
}

fn assert_first_samples(kind: Kind, label: &str) {
    let Some(server) = Server::start(kind, label) else {
        return;
    };
    let mut client = Client::connect(&server.runtime().join("pulse/native")).unwrap();
    client.watch_apps(true).unwrap();
    until(&mut client, |audio| audio.entries.is_some());
    let kept = client.set_silent(&identity("Firefox"), &[volume_raw(30)], false);
    assert_ne!(kept.unwrap(), Kept::No);
    client.watch_apps(false).unwrap();

    let loudest = first_stream(&server, "Firefox").into_iter().max().unwrap();

    assert!(
        loudest.abs_diff(AT_THIRTY) <= SLACK.unsigned_abs(),
        "loudest sample {loudest}, expected {AT_THIRTY} from the first one on"
    );

    // An app nobody touched is as loud as its signal, so the recording can tell.
    let other = first_stream(&server, "Other").into_iter().max().unwrap();
    assert!(
        other.abs_diff(LOUD) <= SLACK.unsigned_abs(),
        "untouched app at {other}"
    );
}

/// Serves the client until the server has nothing more to say.
fn drain(client: &mut Client) {
    while wait_readable(client.fd(), std::time::Duration::from_millis(250)).unwrap() {
        client.dispatch().unwrap();
    }
}

#[test]
fn pulseaudio_starts_the_first_stream_at_the_chosen_level() {
    assert_first_samples(Kind::PulseAudio, "pulse-first-pa");
}

#[test]
fn pipewire_starts_the_first_stream_at_the_chosen_level() {
    assert_first_samples(Kind::PipeWire { restore: true }, "pulse-first-pw");
}

#[test]
fn pipewire_without_stream_restore_takes_the_level_on_the_first_stream() {
    let kind = Kind::PipeWire { restore: false };
    let Some(server) = Server::start(kind, "pulse-first-off") else {
        return;
    };
    let mut client = Client::connect(&server.runtime().join("pulse/native")).unwrap();
    client.watch_apps(true).unwrap();
    until(&mut client, |audio| audio.entries.is_some());
    // The server takes the level and forgets it: the caller still has to check the stream.
    let kept = client.set_silent(&identity("Firefox"), &[volume_raw(30)], false);
    assert_ne!(kept.unwrap(), Kept::No);
    client.watch_apps(false).unwrap();

    let _player = server.play("Firefox", 2);
    until(&mut client, |audio| stream(audio, "Firefox").is_some());
    let index = stream(&client.snapshot, "Firefox").unwrap().index;
    client
        .command(AudioCommand::StreamVolume {
            index,
            volume: volume_raw(30),
        })
        .unwrap();
    until(&mut client, |audio| {
        stream(audio, "Firefox").is_some_and(|stream| stream.percent() == 30)
    });
}

#[test]
fn pipewire_keeps_the_level_of_many_apps_changed_at_once() {
    let Some(server) = Server::start(Kind::PipeWire { restore: true }, "pulse-many") else {
        return;
    };
    let mut client = Client::connect(&server.runtime().join("pulse/native")).unwrap();
    client.watch_apps(true).unwrap();
    until(&mut client, |audio| audio.entries.is_some());
    // Mono, stereo and surround streams, as the last stream's channel count is not known.
    let apps: Vec<(String, u8)> = (0..12)
        .map(|number| (format!("App{number}"), [1, 2, 6][number % 3]))
        .collect();

    for (app, _) in &apps {
        let kept = client.set_silent(&identity(app), &[volume_raw(30)], false);
        assert_eq!(kept.unwrap(), Kept::Unsure);
    }
    client.watch_apps(false).unwrap();
    drain(&mut client);

    let _players: Vec<_> = apps
        .iter()
        .map(|(app, channels)| server.play(app, *channels))
        .collect();
    until(&mut client, |audio| {
        apps.iter()
            .all(|(app, _)| stream(audio, app).is_some_and(|at| at.level() > 0))
    });

    for (app, channels) in &apps {
        let volume = &stream(&client.snapshot, app).unwrap().volume;
        assert_eq!(volume.len(), usize::from(*channels));
        assert!(
            volume.iter().all(|at| at.abs_diff(volume_raw(30)) <= 1),
            "{app} on {channels} channels: {volume:?}"
        );
    }
}
