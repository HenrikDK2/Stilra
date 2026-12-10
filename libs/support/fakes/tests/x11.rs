//! The raw X11 clients against a scripted X server that records every request, so a client
//! that sends a wrong atom, glyph, mask or message fails here and not in a journey.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::{JoinHandle, spawn};
use stilra_fakes::x11::X;
use stilra_fakes::x11_clients as clients;

const ROOT: u32 = 0x100;
const BASE: u32 = 0x400000;
const XI: u8 = 131;

type Request = (u8, u8, Vec<u8>);

struct Server {
    path: PathBuf,
    requests: Receiver<Request>,
    thread: JoinHandle<()>,
}

fn unique(name: &str) -> PathBuf {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "stilra-x11-{}-{}",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");

    dir.join(name)
}

fn reply(data: u8, fields: &[u8]) -> Vec<u8> {
    let mut packet = vec![1, data, 0, 0, 0, 0, 0, 0];
    packet.extend(fields);
    packet.resize(32, 0);
    packet
}

fn setup() -> Vec<u8> {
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
fn serve(extensions: &'static [&'static str], events: Vec<[u8; 32]>) -> Server {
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
    fn client(&self) -> X {
        X::connect(&self.path, &Default::default()).expect("connect")
    }

    fn finish(self) -> Vec<Request> {
        self.thread.join().expect("server");
        self.requests.try_iter().collect()
    }
}

fn fifo() -> PathBuf {
    let path = unique("fifo");
    let status = std::process::Command::new("mkfifo")
        .arg(&path)
        .status()
        .expect("mkfifo");
    assert!(status.success());

    path
}

/// Queue `count` bytes and keep the pipe open: a reader that opens late still finds them.
fn feed(fifo: &Path, count: usize) -> std::fs::File {
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(fifo)
        .expect("open fifo");
    file.write_all(&vec![b'x'; count]).expect("write fifo");

    file
}

fn word(body: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([body[at], body[at + 1], body[at + 2], body[at + 3]])
}

/// Run `client` against `server` on a thread and feed the FIFO `count` times.
fn run(server: Server, fifo: &Path, count: usize, client: impl FnOnce(X) + Send + 'static) -> Vec<Request> {
    let x = server.client();
    let held = feed(fifo, count);
    let thread = spawn(move || client(x));
    thread.join().expect("client");
    drop(held);

    drop(std::fs::remove_file(fifo));
    // The client's socket closed with the thread: the server sees EOF and returns.
    server.finish()
}

#[test]
fn activate_asks_the_root_to_activate_its_mapped_window() {
    let server = serve(&[], vec![]);
    let queue = fifo();
    let path = queue.clone();
    let requests = run(server, &queue, 2, move |x| {
        clients::activate(x, "journey-x11", &path).expect("activate");
    });

    let create = requests.iter().find(|r| r.0 == 1).expect("CreateWindow");
    let window = word(&create.2, 0);
    let class = requests.iter().find(|r| r.0 == 18 && word(&r.2, 4) == 67).expect("WM_CLASS");
    assert_eq!(&class.2[20..20 + 24], b"journey-x11\0journey-x11\0");
    assert!(requests.iter().any(|r| r.0 == 8 && word(&r.2, 0) == window), "mapped");

    // Atoms are handed out in request order from 100: _NET_WM_PID, then _NET_ACTIVE_WINDOW.
    let send = requests.iter().find(|r| r.0 == 25).expect("SendEvent");
    assert_eq!(word(&send.2, 0), ROOT, "sent to the root");
    assert_eq!(word(&send.2, 4), 0x180000, "substructure mask");
    assert_eq!(&send.2[8..10], &[33, 32], "ClientMessage, format 32");
    assert_eq!(word(&send.2, 12), window, "window");
    assert_eq!(word(&send.2, 16), 101, "_NET_ACTIVE_WINDOW");
    assert_eq!(word(&send.2, 20), 1, "source: application");
}

#[test]
fn buttons_log_core_and_raw_events_for_a_mapped_window() {
    let mut raw = [0u8; 32];
    raw[0] = 35;
    raw[8..10].copy_from_slice(&15u16.to_le_bytes());
    raw[16..20].copy_from_slice(&1u32.to_le_bytes());
    let mut release = raw;
    release[8..10].copy_from_slice(&16u16.to_le_bytes());
    let mut core = [0u8; 32];
    core[0] = 4;
    core[1] = 3;
    let mut key = raw;
    key[8..10].copy_from_slice(&13u16.to_le_bytes());
    let server = serve(&["XInputExtension"], vec![raw, core, key, release]);
    let log = unique("log");
    let x = server.client();
    clients::buttons(x, "journey-buttons", &log, false).expect("buttons");
    let requests = server.finish();

    assert_eq!(
        std::fs::read_to_string(&log).expect("log"),
        "ready\nraw press 1\ncore press 3\nrawkey press 1\nraw release 1\n"
    );
    let select = requests.iter().find(|r| r.0 == XI && r.1 == 46).expect("XISelectEvents");
    assert_eq!(word(&select.2, 0), ROOT);
    assert_eq!(&select.2[12..16], &[0, 0x80, 1, 0], "raw button press and release only");
    assert!(requests.iter().any(|r| r.0 == 8), "the window is mapped");
}

#[test]
fn bare_hook_selects_raw_keys_and_never_maps() {
    let server = serve(&["XInputExtension"], vec![[0u8; 32]]);
    let log = unique("log");
    let x = server.client();
    clients::buttons(x, "journey-hook", &log, true).expect("buttons");
    let requests = server.finish();
    let select = requests.iter().find(|r| r.0 == XI && r.1 == 46).expect("XISelectEvents");

    assert_eq!(&select.2[12..16], &[0, 0xE0, 1, 0]);
    assert!(!requests.iter().any(|r| r.0 == 8), "a hook has no window");
}

#[test]
fn cursor_window_shows_an_arrow_with_a_hand_child() {
    let server = serve(&[], vec![]);
    let queue = fifo();
    let path = queue.clone();
    let requests = run(server, &queue, 1, move |x| {
        clients::cursor(x, "journey-cursor", &path, false).expect("cursor");
    });
    let glyphs: Vec<(u32, u16, u16)> = requests
        .iter()
        .filter(|r| r.0 == 94)
        .map(|r| (word(&r.2, 0), u16::from_le_bytes([r.2[12], r.2[13]]), u16::from_le_bytes([r.2[14], r.2[15]])))
        .collect();

    assert_eq!(glyphs.len(), 2);
    assert_eq!((glyphs[0].1, glyphs[0].2), (60, 61), "hand2 and its mask");
    assert_eq!((glyphs[1].1, glyphs[1].2), (68, 69), "left_ptr and its mask");
    let (hand, arrow) = (glyphs[0].0, glyphs[1].0);
    let change = requests.iter().find(|r| r.0 == 2).expect("ChangeWindowAttributes");
    assert_eq!((word(&change.2, 4), word(&change.2, 8)), (0x4000, arrow));
    let creates: Vec<_> = requests.iter().filter(|r| r.0 == 1).collect();
    let child = creates[1];
    assert_eq!(word(&child.2, 4), word(&creates[0].2, 0), "child of the window");
    assert_eq!(u16::from_le_bytes([child.2[12], child.2[13]]), 150);
    assert_eq!(word(&child.2, 24), 0x4002, "background and cursor");
    assert_eq!((word(&child.2, 28), word(&child.2, 32)), (0xFF0000, hand));
    let maps: Vec<_> = requests.iter().filter(|r| r.0 == 8).map(|r| word(&r.2, 0)).collect();
    assert_eq!(maps, [word(&creates[0].2, 0), word(&child.2, 0)], "parent maps first");
}

#[test]
fn bare_cursor_window_defines_no_cursor() {
    let server = serve(&[], vec![]);
    let queue = fifo();
    let path = queue.clone();
    let requests = run(server, &queue, 1, move |x| {
        clients::cursor(x, "journey-cursor", &path, true).expect("cursor");
    });

    assert!(!requests.iter().any(|r| r.0 == 94 || r.0 == 2), "no cursor of its own");
    let create = requests.iter().find(|r| r.0 == 1).expect("CreateWindow");
    assert_eq!(word(&create.2, 28), 0x00FF00, "green");
}

#[test]
fn dri3_result_follows_the_extension_query() {
    for (extensions, expected) in [(&["DRI3"][..], "dri3=1\n"), (&[][..], "dri3=0\n")] {
        let server = serve(extensions, vec![]);
        let queue = fifo();
        let path = queue.clone();
        let result = unique("result");
        let target = result.clone();
        let requests = run(server, &queue, 1, move |x| {
            clients::dri3(x, "journey-dri3", &path, &target).expect("dri3");
        });

        assert_eq!(std::fs::read_to_string(&result).expect("result"), expected);
        let create = requests.iter().find(|r| r.0 == 1).expect("CreateWindow");
        assert_eq!(word(&create.2, 28), 0x0000FF, "blue");
    }
}
