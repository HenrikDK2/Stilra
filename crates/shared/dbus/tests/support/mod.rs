use shared_dbus::{Connection, Kind, Message, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub struct Bus {
    _daemon: Process,
    directory: PathBuf,
    pub address: String,
}

impl Bus {
    pub fn start() -> Option<Self> {
        let directory = std::env::temp_dir().join(format!("shared-dbus-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let address = format!("unix:path={}", directory.join("bus").display());
        let child = Command::new("dbus-daemon")
            .args([
                &std::env::var("DBUS_TEST_SESSION_CONFIG")
                    .map(|path| format!("--config-file={path}"))
                    .unwrap_or_else(|_| "--session".into()),
                "--nofork",
                "--print-address=1",
                &format!("--address={address}"),
            ])
            .stdout(Stdio::piped())
            .spawn();
        let mut daemon = match child {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                std::fs::remove_dir(&directory).unwrap();
                eprintln!("SKIP private bus flow: dbus-daemon absent");
                return None;
            }
            result => Process(result.unwrap()),
        };

        let mut ready = String::new();
        BufReader::new(daemon.0.stdout.take().unwrap())
            .read_line(&mut ready)
            .unwrap();
        assert!(ready.starts_with(&address));

        Some(Self {
            _daemon: daemon,
            directory,
            address,
        })
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

// Stable std exposes the fd but has no readiness wait. Use a persistent select
// helper so this flow can exercise exactly the same nonblocking API as epoll.
const WAIT: &str = r#"
import os, select
while mode := os.read(1, 1):
    reads, writes, _ = select.select([0], [0] if mode == b'w' else [], [], 3)
    os.write(1, bytes([bool(reads) + 2 * bool(writes)]))
"#;

/// Readiness bits the waiter script reports in its one-byte answer.
const READABLE: u8 = 1;
const WRITABLE: u8 = 2;

pub struct Peer {
    pub bus: Connection,
    _waiter: Process,
    control: UnixStream,
    pending: Vec<Message>,
}

impl Peer {
    pub fn new(address: &str) -> Self {
        let bus = Connection::connect(address).unwrap();
        let (control, child_control) = UnixStream::pair().unwrap();
        control
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let waiter = Command::new("python3")
            .args(["-c", WAIT])
            .stdin(bus.as_fd().try_clone_to_owned().unwrap())
            .stdout(Stdio::from(std::os::fd::OwnedFd::from(child_control)))
            .spawn()
            .unwrap();
        let mut peer = Self {
            bus,
            _waiter: Process(waiter),
            control,
            pending: vec![],
        };

        // The Hello call always has serial 1. Its reply carries the unique name.
        let hello = peer.reply(1);

        let unique_name = match hello.body.as_slice() {
            [Value::String(name)] => name,
            body => panic!("unexpected Hello reply {body:?}"),
        };

        assert!(unique_name.starts_with(':'));

        peer
    }

    pub fn receive(&mut self, matches: impl Fn(&Message) -> bool) -> Message {
        loop {
            if let Some(index) = self.pending.iter().position(&matches) {
                return self.pending.remove(index);
            }

            let mode = if self.bus.wants_write() { b"w" } else { b"r" };
            self.control.write_all(mode).unwrap();
            let mut ready = [0];
            self.control.read_exact(&mut ready).unwrap();
            assert_ne!(ready[0], 0, "bus readiness timeout");

            if ready[0] & WRITABLE != 0 {
                self.bus.flush().unwrap();
            }

            if ready[0] & READABLE != 0 {
                self.pending.extend(self.bus.poll_read().unwrap());
            }
        }
    }

    pub fn reply(&mut self, serial: u32) -> Message {
        let message = self.receive(|message| message.reply_serial == Some(serial));
        assert_eq!(message.kind, Kind::Return, "{:?}", message.body);

        message
    }
}
