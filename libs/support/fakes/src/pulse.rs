//! A private PulseAudio native-protocol server (Python `pulse_case.py`).
//!
//! Binds the socket before [`Pulse::start`] returns, so a client that connects right after
//! never misses it. Every state change the client causes is recorded as an [`Event`].

use crate::pulse_answer::{Event, GET_SOURCE_INFO_LIST, REFUSED, answer};
use crate::pulse_state::{Config, State};
use crate::pulse_wire::{event, frame, number};
use crate::runner::Log;
use std::io::{Read, Result, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

pub use crate::pulse_answer::Event as PulseEvent;
pub use crate::pulse_state::Config as PulseConfig;

/// Subscription mask bit of clients.
const CLIENT_EVENTS: u32 = 1 << 5;

struct Shared {
    state: Mutex<State>,
    events: Log<Event>,
    clients: Mutex<Vec<Arc<Mutex<UnixStream>>>>,
    stop: AtomicBool,
    bench_watchers: bool,
}

pub struct Pulse {
    shared: Arc<Shared>,
    path: PathBuf,
    acceptor: Option<JoinHandle<()>>,
}

impl Pulse {
    /// Listen on `path`. Set `bench_watchers` to stamp the first source list read
    /// (`WM_BENCH_WATCHERS` in the Python fake).
    pub fn start(path: &Path, config: Config, bench_watchers: bool) -> Result<Self> {
        let listener = UnixListener::bind(path)?;
        let shared = Arc::new(Shared {
            state: Mutex::new(State::new(config)),
            events: Log::default(),
            clients: Mutex::new(Vec::new()),
            stop: AtomicBool::new(false),
            bench_watchers,
        });
        let accepting = shared.clone();
        let acceptor = std::thread::spawn(move || accept(&listener, &accepting));

        Ok(Self {
            shared,
            path: path.into(),
            acceptor: Some(acceptor),
        })
    }

    /// Block until the client causes `matches`, and return it.
    pub fn expect(&self, matches: impl Fn(&Event) -> bool) -> Event {
        self.shared.events.expect(matches)
    }

    /// The next event, waiting as long as it takes.
    pub fn next_event(&self) -> Event {
        self.shared.events.take(|_| true)
    }

    /// Push a subscription event (`kind` is facility and type flags) to every client.
    pub fn emit(&self, kind: u32, index: u32) {
        let packet = frame(&event(kind, index));

        for client in self.shared.clients.lock().unwrap().iter() {
            let _ = client.lock().unwrap().write_all(&packet);
        }
    }

    /// An application connects without playing. Servers tell subscribers only.
    pub fn connect_app(&self, name: &str) {
        let mut state = self.shared.state.lock().unwrap();
        let index = state.apps.connect(name);
        let subscribed = state.apps.mask & CLIENT_EVENTS != 0;
        drop(state);

        if subscribed {
            self.emit(5, index);
        }
    }

    /// An application plays. Returns the level its first sample has.
    pub fn start_app(&self, name: &str) -> u32 {
        let (index, volume) = {
            let mut state = self.shared.state.lock().unwrap();
            let index = state.apps.start(name);
            let volume = state.apps.stream(index).map_or(0, |stream| stream.volume);
            (index, volume)
        };
        self.emit(2, index);

        volume
    }

    /// Every stream of the application ends.
    pub fn stop_app(&self, name: &str) {
        let mut state = self.shared.state.lock().unwrap();
        state.apps.streams.retain(|stream| stream.name != name);
        drop(state);
        self.emit(0x22, 0);
    }

    /// The server runs without `module-stream-restore`.
    pub fn without_restore(&self) {
        self.shared.state.lock().unwrap().apps.no_restore = true;
    }

    /// The server says it is PipeWire's.
    pub fn as_pipewire(&self) {
        self.shared.state.lock().unwrap().apps.pipewire = true;
    }

    /// Subscription mask the client asked for last.
    pub fn subscription(&self) -> u32 {
        self.shared.state.lock().unwrap().apps.mask
    }

    pub fn volume(&self) -> u32 {
        self.shared.state.lock().unwrap().volume
    }
}

impl Drop for Pulse {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        // A connection wakes the blocked accept so the thread sees the stop flag.
        let _ = UnixStream::connect(&self.path);

        if let Some(acceptor) = self.acceptor.take() {
            let _ = acceptor.join();
        }

        for client in self.shared.clients.lock().unwrap().drain(..) {
            let _ = client.lock().unwrap().shutdown(std::net::Shutdown::Both);
        }

        let _ = std::fs::remove_file(&self.path);
    }
}

fn accept(listener: &UnixListener, shared: &Arc<Shared>) {
    for stream in listener.incoming() {
        if shared.stop.load(Ordering::SeqCst) {
            return;
        }

        let Ok(stream) = stream else { continue };
        let Ok(writer) = stream.try_clone() else {
            continue;
        };

        let writer = Arc::new(Mutex::new(writer));
        shared.clients.lock().unwrap().push(writer.clone());
        let shared = shared.clone();
        std::thread::spawn(move || {
            if let Err(reason) = client(stream, &writer, &shared) {
                shared.events.push(Event::Unexpected(reason));
            }
        });
    }
}

fn read_packet(stream: &mut UnixStream) -> Result<Option<Vec<u8>>> {
    let mut header = [0; 20];

    if stream.read(&mut header[..1])? == 0 {
        return Ok(None);
    }

    stream.read_exact(&mut header[1..])?;
    let size = u32::from_be_bytes(header[..4].try_into().expect("four bytes")) as usize;
    let mut body = vec![0; size];
    stream.read_exact(&mut body)?;

    Ok(Some(body))
}

fn client(
    mut stream: UnixStream,
    writer: &Mutex<UnixStream>,
    shared: &Shared,
) -> std::result::Result<(), String> {
    while let Some(body) = read_packet(&mut stream).map_err(|error| error.to_string())? {
        if body.len() < 10 {
            return Err(format!("short packet {body:?}"));
        }

        let command = u32::from_be_bytes(body[1..5].try_into().expect("four bytes"));
        let tag = &body[5..10];
        let answered = answer(&mut shared.state.lock().unwrap(), command, &body[10..]);
        // Error code 19 says that the extension is missing.
        let (kind, (reply, pushes, recorded)) = match answered {
            Err(reason) if reason == REFUSED => (0, (number(19), vec![], None)),
            answered => (2, answered?),
        };

        let mut packets = frame(&[number(kind), tag.to_vec(), reply].concat());

        for push in pushes {
            packets.extend(frame(&push));
        }

        // Recorded before the reply goes out, as the Python fake printed while answering.
        if let Some(recorded) = recorded {
            shared.events.push(recorded);
        }

        writer
            .lock()
            .unwrap()
            .write_all(&packets)
            .map_err(|error| error.to_string())?;

        if command == GET_SOURCE_INFO_LIST && shared.bench_watchers {
            shared
                .events
                .push(Event::AudioSnapshot(stilra_sys::time::monotonic_ns()));
        }
    }

    Ok(())
}
