//! The raw X11 clipboard clients of the `xwayland_clipboard` journeys, with command lines
//! `x11-clipboard CLASS FIFO LOG own TEXT` and `x11-clipboard CLASS FIFO LOG paste`.
//!
//! The owner holds `CLIPBOARD` and answers `SelectionRequest` for `UTF8_STRING` and `TARGETS`
//! (anything else is refused); the first FIFO byte makes it exit, which drops the connection so
//! the server clears the selection. The paste client asks for `UTF8_STRING` on the first FIFO
//! byte and logs the result. Log lines: `ready`, `served utf8|targets`, `refused`, `pasted TEXT`,
//! `refused`, `timeout`.

use crate::x11::{OP_CONVERT_SELECTION, OP_SEND_EVENT, OP_SET_SELECTION_OWNER, X};

use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use std::time::Duration;

const SELECTION_REQUEST: u8 = 30;
const SELECTION_NOTIFY: u8 = 31;
const ATOM_ATOM: u32 = 4;
const POLL: Duration = Duration::from_millis(50);
/// A paste that gets no answer by then is logged as `timeout`, not waited on forever.
const PASTE_LIMIT_NS: u64 = 5_000_000_000;

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn log_to(path: &Path) -> io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
}

/// A small window that owns or requests the selection.
fn holder(x: &mut X, label: &str) -> io::Result<u32> {
    let id = x.new_id();
    let (root, white) = (x.root, x.white);
    x.create_window(id, root, (10, 10), 0x2, &[white])?;
    x.set_class(id, label)?;

    Ok(id)
}

/// Body of the SendEvent request carrying a SelectionNotify to `requestor`.
pub fn notify_message(
    requestor: u32,
    selection: u32,
    target: u32,
    property: u32,
    time: u32,
) -> Vec<u8> {
    let mut body = requestor.to_le_bytes().to_vec();
    body.extend(0u32.to_le_bytes());
    body.extend([SELECTION_NOTIFY, 0, 0, 0]);

    for word in [time, requestor, selection, target, property, 0, 0] {
        body.extend(word.to_le_bytes());
    }

    body
}

/// Owns CLIPBOARD with `text` until the first FIFO byte.
pub fn own(mut x: X, label: &str, fifo: &Path, log: &Path, text: &str) -> io::Result<()> {
    let window = holder(&mut x, label)?;
    let (clipboard, utf8, targets) = (
        x.atom("CLIPBOARD")?,
        x.atom("UTF8_STRING")?,
        x.atom("TARGETS")?,
    );
    x.request(
        OP_SET_SELECTION_OWNER,
        0,
        &[
            window.to_le_bytes(),
            clipboard.to_le_bytes(),
            0u32.to_le_bytes(),
        ]
        .concat(),
    )?;
    x.set_read_timeout(Some(POLL))?;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let fifo = fifo.to_path_buf();
    std::thread::spawn(move || {
        let _ = std::fs::File::open(fifo).and_then(|mut file| file.read_exact(&mut [0u8; 1]));
        flag.store(true, Ordering::SeqCst);
    });
    let mut out = log_to(log)?;
    out.write_all(b"ready\n")?;

    while !stop.load(Ordering::SeqCst) {
        let event = match x.read32() {
            Ok(event) => event,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }

            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(error) => return Err(error),
        };

        if event[0] & 0x7f != SELECTION_REQUEST {
            continue;
        }

        let (requestor, selection, target) = (word(&event, 12), word(&event, 16), word(&event, 20));
        let time = word(&event, 4);

        let property = match word(&event, 24) {
            0 => target,
            property => property,
        };

        let served = if target == utf8 {
            x.property(requestor, property, utf8, 8, text.as_bytes())?;
            Some("utf8")
        } else if target == targets {
            let atoms = [targets.to_le_bytes(), utf8.to_le_bytes()].concat();
            x.property(requestor, property, ATOM_ATOM, 32, &atoms)?;
            Some("targets")
        } else {
            None
        };
        let answer = if served.is_some() { property } else { 0 };
        x.request(
            OP_SEND_EVENT,
            0,
            &notify_message(requestor, selection, target, answer, time),
        )?;
        out.write_all(
            format!(
                "{}\n",
                served.map_or("refused".into(), |name| format!("served {name}"))
            )
            .as_bytes(),
        )?;
    }

    Ok(())
}

/// Asks for CLIPBOARD as `UTF8_STRING` on the first FIFO byte and logs the answer.
pub fn paste(mut x: X, label: &str, fifo: &Path, log: &Path) -> io::Result<()> {
    let window = holder(&mut x, label)?;
    let (clipboard, utf8, transfer) = (
        x.atom("CLIPBOARD")?,
        x.atom("UTF8_STRING")?,
        x.atom("STILRA_PASTE")?,
    );
    x.sync()?;
    let mut out = log_to(log)?;
    out.write_all(b"ready\n")?;
    crate::x11_clients::wait_byte(fifo)?;
    x.set_read_timeout(Some(POLL))?;
    let body = [window, clipboard, utf8, transfer, 0]
        .map(u32::to_le_bytes)
        .concat();
    x.request(OP_CONVERT_SELECTION, 0, &body)?;
    let start = stilra_sys::time::monotonic_ns();

    let property = loop {
        if stilra_sys::time::monotonic_ns() - start > PASTE_LIMIT_NS {
            return out.write_all(b"timeout\n");
        }

        match x.read32() {
            Ok(event) if event[0] & 0x7f == SELECTION_NOTIFY => break word(&event, 20),
            Ok(_) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            Err(error) => return Err(error),
        }
    };

    x.set_read_timeout(None)?;

    if property == 0 {
        return out.write_all(b"refused\n");
    }

    let value = x.property_value(window, property, true)?;
    let text = value.map_or(String::new(), |(_, bytes)| {
        String::from_utf8_lossy(&bytes).into_owned()
    });

    out.write_all(format!("pasted {text}\n").as_bytes())
}
