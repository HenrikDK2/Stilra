//! A scripted X server that records every request, shared by the X11 client tests.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::thread::{JoinHandle, spawn};
use stilra_fakes::x11::X;

pub const ROOT: u32 = 0x100;
pub const BASE: u32 = 0x400000;
pub const XI: u8 = 131;

pub type Request = (u8, u8, Vec<u8>);

pub struct Server {
    path: Fixture,
    requests: Receiver<Request>,
    thread: JoinHandle<()>,
}

#[derive(Clone)]
pub struct Fixture {
    _root: Arc<stilra_test::Sandbox>,
    path: PathBuf,
}

impl AsRef<Path> for Fixture {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}
impl std::ops::Deref for Fixture {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.path
    }
}

pub fn unique(name: &str) -> Fixture {
    let root = Arc::new(stilra_test::Sandbox::new("stilra-x11"));
    Fixture {
        path: root.join(name),
        _root: root,
    }
}

pub fn reply(data: u8, fields: &[u8]) -> Vec<u8> {
    let mut packet = vec![1, data, 0, 0, 0, 0, 0, 0];
    packet.extend(fields);
    packet.resize(32, 0);

    packet
}

pub fn setup() -> Vec<u8> {
    let mut body = vec![0u8; 80];
    body[4..8].copy_from_slice(&BASE.to_le_bytes());
    body[8..12].copy_from_slice(&0xfffu32.to_le_bytes());
    body[16] = 1;
    body[32] = b'x';
    body[36..40].copy_from_slice(&ROOT.to_le_bytes());
    body[44..48].copy_from_slice(&0xffffffu32.to_le_bytes());
    let mut packet = vec![1, 0, 11, 0, 0, 0, 20, 0];
    packet.extend(body);

    packet
}

/// Serves one client; `extensions` are the names QueryExtension finds, `events` go out after
/// the first GetInputFocus reply, then the connection closes.
pub fn serve(extensions: &'static [&'static str], events: Vec<[u8; 32]>) -> Server {
    let path = unique("X0");
    let listener = UnixListener::bind(&path).expect("bind");
    let (send, requests) = channel();
    let thread = spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        let mut head = [0u8; 12];
        stream.read_exact(&mut head).expect("setup request");
        let names = u16::from_le_bytes([head[6], head[7]]) as usize;
        let data = u16::from_le_bytes([head[8], head[9]]) as usize;
        let mut auth = vec![0u8; names.div_ceil(4) * 4 + data.div_ceil(4) * 4];
        stream.read_exact(&mut auth).expect("auth");
        stream.write_all(&setup()).expect("setup reply");
        let mut atoms: HashMap<Vec<u8>, u32> = HashMap::new();

        loop {
            let mut header = [0u8; 4];

            if stream.read_exact(&mut header).is_err() {
                return;
            }

            let words = u16::from_le_bytes([header[2], header[3]]) as usize;
            let mut body = vec![0u8; words * 4 - 4];
            stream.read_exact(&mut body).expect("request body");
            let (opcode, data) = (header[0], header[1]);
            send.send((opcode, data, body.clone())).expect("record");

            let answer = match (opcode, data) {
                (16, _) => {
                    let name = body[4..4 + body[0] as usize].to_vec();
                    let next = 100 + atoms.len() as u32;
                    let atom = *atoms.entry(name).or_insert(next);
                    Some(reply(0, &atom.to_le_bytes()))
                }
                (98, _) => {
                    let name = String::from_utf8_lossy(&body[4..4 + body[0] as usize]).into_owned();
                    let found = extensions.contains(&name.as_str());
                    Some(reply(0, &[u8::from(found), XI]))
                }
                (43, _) => Some(reply(1, &[])),
                (XI, 47) => Some(reply(0, &[])),
                _ => None,
            };

            if let Some(answer) = answer {
                stream.write_all(&answer).expect("reply");
            }

            if opcode == 43 {
                for event in &events {
                    stream.write_all(event).expect("event");
                }

                if !events.is_empty() {
                    return;
                }
            }
        }
    });

    Server {
        path,
        requests,
        thread,
    }
}

impl Server {
    pub fn client(&self) -> X {
        X::connect(&self.path, &Default::default()).expect("connect")
    }

    pub fn finish(self) -> Vec<Request> {
        self.thread.join().expect("server");
        self.requests.try_iter().collect()
    }
}

pub fn fifo() -> Fixture {
    let path = unique("fifo");
    let status = std::process::Command::new("mkfifo")
        .arg(&*path)
        .status()
        .expect("mkfifo");
    assert!(status.success());

    path
}

/// Keep only a reader after feeding so a short input cannot leave a writer held by the join.
pub fn feed(fifo: &Path, count: usize) -> std::fs::File {
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(fifo)
        .expect("open fifo");
    let reader = std::fs::File::open(fifo).expect("retain queued bytes");
    file.write_all(&vec![b'x'; count]).expect("write fifo");
    reader
}

pub fn word(body: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([body[at], body[at + 1], body[at + 2], body[at + 3]])
}

/// Run `client` against `server` on a thread and feed the FIFO `count` times.
pub fn run(
    server: Server,
    fifo: &Path,
    count: usize,
    client: impl FnOnce(X) + Send + 'static,
) -> Vec<Request> {
    let x = server.client();
    let held = feed(fifo, count);
    let thread = spawn(move || client(x));
    thread.join().expect("client");
    drop(held);

    std::fs::remove_file(fifo).expect("remove fifo");
    // The client's socket closed with the thread: the server sees EOF and returns.
    server.finish()
}
