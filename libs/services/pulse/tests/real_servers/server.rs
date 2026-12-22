//! A private sound server and what the cases do with it.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use stilra_pulse::{Audio, Client, Endpoint, Identity, Kept, Session, SessionEvent, volume_raw};
use stilra_test::{KillOnDrop, Sandbox, Watchdog, needs, needs::check, wait_ready};

/// Amplitude of the played signal and of the same signal at 30 % (the cube of 0.3).
pub const LOUD: i16 = 16_000;
pub const AT_THIRTY: i16 = 432;
pub const SIGNAL: &str = "signal.raw";
/// Rounding and dither of the resampler.
pub const SLACK: i16 = 40;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    PulseAudio,
    PipeWire { restore: bool },
}

impl Kind {
    pub fn programs(self) -> &'static [&'static str] {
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
pub struct Server {
    _daemons: Vec<KillOnDrop>,
    pub sandbox: Sandbox,
}

impl Server {
    pub fn start(kind: Kind, label: &str) -> Option<Self> {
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

    pub fn command(&self, program: &str) -> Command {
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

    pub fn daemon(&mut self, program: &str, args: &[&str]) {
        let child = KillOnDrop::spawn(self.command(program).args(args)).unwrap();
        self._daemons.push(child);
    }

    pub fn runtime(&self) -> PathBuf {
        self.sandbox.join("runtime")
    }

    pub fn appears(&self, socket: &str) {
        let path = self.runtime().join(socket);
        poll_until("the server socket", || path.exists());
    }

    pub fn pactl(&self, args: &[&str]) {
        poll_until("pactl", || succeeds(self.command("pactl").args(args)));
    }

    /// Plays the constant signal as `app` until dropped.
    pub fn play(&self, app: &str, channels: u8) -> KillOnDrop {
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

    pub fn record(&self, file: &Path) -> KillOnDrop {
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

/// Whether `command` succeeds within a second. `pactl` can wait forever on a server that is
/// still coming up, while a new one gets through.
pub fn succeeds(command: &mut Command) -> bool {
    let mut child = KillOnDrop::spawn(command).unwrap();

    for _ in 0..50 {
        if let Some(status) = child.try_wait().unwrap() {
            return status.success();
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    false
}

pub fn poll_until(what: &str, mut ready: impl FnMut() -> bool) {
    let _guard = Watchdog::start(what, std::time::Duration::from_secs(20));
    while !ready() {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Serves the client until `done`.
pub fn until(client: &mut Client, done: impl Fn(&Audio) -> bool) {
    let _guard = Watchdog::start("a sound server state", std::time::Duration::from_secs(20));
    while !(client.snapshot.available && done(&client.snapshot)) {
        wait_ready(client.fd(), client.wants_write());
        client.dispatch().unwrap();
    }
}

pub fn stream<'a>(audio: &'a Audio, app: &str) -> Option<&'a Endpoint> {
    audio
        .streams
        .iter()
        .find(|stream| stream.app.name.as_deref() == Some(app))
}

pub fn identity(app: &str) -> Identity {
    Identity {
        name: Some(app.into()),
        entry: Some(format!("sink-input-by-application-name:{app}")),
        ..Identity::default()
    }
}

pub fn samples(file: &Path) -> Vec<i16> {
    let bytes = fs::read(file).unwrap_or_default();
    let (pairs, _) = bytes.as_chunks::<2>();

    pairs.iter().map(|pair| i16::from_le_bytes(*pair)).collect()
}

/// What the first stream of `app` sounds like.
pub fn first_stream(server: &Server, app: &str) -> Vec<i16> {
    let file = server.sandbox.join(app);
    let _recorder = server.record(&file);
    poll_until("the recording to run", || samples(&file).len() > 4_800);
    let _player = server.play(app, 2);
    poll_until("half a second of sound", || {
        samples(&file).iter().filter(|level| **level > 20).count() > 48_000
    });

    samples(&file)
}

/// Stores a level for a silent app the way the panel does for this server.
pub fn store(server: &Server, client: &mut Client, app: &Identity, percent: u16, muted: bool) {
    let volume = [volume_raw(percent)];

    if client.snapshot.session_managed {
        let mut session = Session::connect(&server.runtime().join("pipewire-0")).unwrap();
        assert!(session.write(app, &volume, muted).unwrap());
        let events = answers(&mut session);
        assert_eq!(events, [SessionEvent::Stored { app: app.clone() }]);
    } else {
        client.watch_apps(true).unwrap();
        until(client, |audio| audio.entries.is_some());
        assert_eq!(client.set_silent(app, &volume, muted).unwrap(), Kept::Yes);
        client.watch_apps(false).unwrap();
    }
}

/// Serves the session until nothing is on its way.
pub fn answers(session: &mut Session) -> Vec<SessionEvent> {
    let _guard = Watchdog::start("the session manager", std::time::Duration::from_secs(20));
    while !session.idle() {
        wait_ready(session.fd(), session.wants_write());
        session.dispatch().unwrap();
    }

    session.take_events()
}

pub fn connect(server: &Server) -> Client {
    let mut client = Client::connect(&server.runtime().join("pulse/native")).unwrap();
    until(&mut client, |_| true);

    client
}
