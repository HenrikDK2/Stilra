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

use std::sync::atomic::AtomicU32;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

struct Subscriber {
    stream: UnixStream,
    mask: AtomicU32,
    send: SyncSender<Vec<u8>>,
}

impl Subscriber {
    fn push(&self, kind: u32, packet: &[u8]) -> Result<()> {
        if self.mask.load(Ordering::Acquire) & (1 << (kind & 15)) != 0 {
            self.enqueue(packet.to_vec())?;
        }
        Ok(())
    }
    fn enqueue(&self, packet: Vec<u8>) -> Result<()> {
        self.send
            .try_send(packet)
            .map_err(|_| std::io::Error::other("Pulse reader stalled or disconnected"))
    }
}
fn subscriber(stream: UnixStream) -> Result<(Arc<Subscriber>, Receiver<Vec<u8>>)> {
    stream.set_write_timeout(Some(crate::bus::TIMEOUT))?;
    let (send, queue) = sync_channel(64);
    Ok((
        Arc::new(Subscriber {
            stream,
            mask: AtomicU32::new(0),
            send,
        }),
        queue,
    ))
}

struct Shared {
    state: Mutex<State>,
    events: Log<Event>,
    clients: Mutex<Vec<Arc<Subscriber>>>,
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
        broadcast(&self.shared, kind, &frame(&event(kind, index)));
    }

    /// An application connects without playing. Servers tell subscribers only.
    pub fn connect_app(&self, name: &str) {
        let mut state = self.shared.state.lock().unwrap();
        let index = state.apps.connect(name);
        drop(state);
        self.emit(5, index);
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

    /// Combined subscriptions of connected clients.
    pub fn subscription(&self) -> u32 {
        self.shared
            .clients
            .lock()
            .unwrap()
            .iter()
            .fold(0, |mask, c| mask | c.mask.load(Ordering::Acquire))
    }

    pub fn volume(&self) -> u32 {
        self.shared.state.lock().unwrap().volume
    }
}

impl Drop for Pulse {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        // A connection wakes the blocked accept so the thread sees the stop flag.
        UnixStream::connect(&self.path).expect("wake Pulse listener");

        if let Some(acceptor) = self.acceptor.take() {
            acceptor.join().expect("Pulse acceptor");
        }

        for client in self.shared.clients.lock().unwrap().drain(..) {
            disconnect(&client);
        }

        std::fs::remove_file(&self.path).expect("remove Pulse socket");
    }
}

fn accept(listener: &UnixListener, shared: &Arc<Shared>) {
    for stream in listener.incoming() {
        if shared.stop.load(Ordering::SeqCst) {
            return;
        }

        let stream = stream.expect("Pulse accept");
        let (writer, queue) =
            subscriber(stream.try_clone().expect("clone Pulse socket")).expect("Pulse writer");
        shared.clients.lock().unwrap().push(writer.clone());
        let shared = shared.clone();
        let sending = writer.clone();
        let socket = writer.stream.try_clone().expect("Pulse output");
        std::thread::spawn(move || {
            let mut socket = socket;
            for packet in queue {
                if let Err(error) = socket.write_all(&packet) {
                    eprintln!("Pulse output: {error}");
                    if let Err(e) = socket.shutdown(std::net::Shutdown::Both) {
                        eprintln!("Pulse shutdown: {e}");
                    }

                    break;
                }
            }
        });
        std::thread::spawn(move || {
            if let Err(reason) = client(stream, &sending, &shared) {
                shared.events.push(Event::Unexpected(reason));
            }

            shared
                .clients
                .lock()
                .unwrap()
                .retain(|c| !Arc::ptr_eq(c, &sending));
            disconnect(&sending);
        });
    }
}
fn disconnect(client: &Subscriber) {
    if let Err(e) = client.stream.shutdown(std::net::Shutdown::Both) {
        eprintln!("Pulse shutdown: {e}");
    }
}
fn broadcast(shared: &Shared, kind: u32, packet: &[u8]) {
    for client in shared.clients.lock().unwrap().iter() {
        if let Err(error) = client.push(kind, packet) {
            shared.events.push(Event::Unexpected(error.to_string()));
            disconnect(client);
        }
    }
}

fn read_packet(stream: &mut UnixStream) -> Result<Option<Vec<u8>>> {
    let mut header = [0; 20];

    if stream.read(&mut header[..1])? == 0 {
        return Ok(None);
    }

    stream.read_exact(&mut header[1..])?;
    let size = u32::from_be_bytes(header[..4].try_into().expect("four bytes")) as usize;
    if size > 16 * 1024 * 1024 {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; size];
    stream.read_exact(&mut body)?;

    Ok(Some(body))
}

fn client(
    mut stream: UnixStream,
    writer: &Subscriber,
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

        if command == crate::pulse_answer::SUBSCRIBE {
            writer.mask.store(
                u32::from_be_bytes(body[11..15].try_into().expect("validated mask")),
                Ordering::Release,
            );
        }
        writer
            .enqueue(frame(&[number(kind), tag.to_vec(), reply].concat()))
            .map_err(|e| e.to_string())?;
        for push in pushes {
            let kind = u32::from_be_bytes(push[11..15].try_into().expect("subscription event"));
            broadcast(shared, kind, &frame(&push));
        }
        if let Some(recorded) = recorded {
            shared.events.push(recorded);
        }

        if command == GET_SOURCE_INFO_LIST && shared.bench_watchers {
            shared
                .events
                .push(Event::AudioSnapshot(stilra_sys::time::monotonic_ns()));
        }
    }

    Ok(())
}

#[test]
fn stalled_peer_does_not_hold_other_writers() {
    let (a, _blocked) = UnixStream::pair().unwrap();
    let (b, mut reader) = UnixStream::pair().unwrap();
    let (first, _queue) = subscriber(a).unwrap();
    let (second, queue) = subscriber(b).unwrap();
    first.mask.store(1, Ordering::Relaxed);
    second.mask.store(1, Ordering::Relaxed);
    while first.send.try_send(vec![1]).is_ok() {}
    assert!(first.push(0, &[2]).is_err());
    second.push(0, &[3]).unwrap();
    let packet = queue.recv().unwrap();
    (&second.stream).write_all(&packet).unwrap();
    reader.read_exact(&mut [0]).unwrap();
}
