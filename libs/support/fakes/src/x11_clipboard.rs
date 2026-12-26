//! The raw X11 clipboard clients of the `xwayland_clipboard` journeys. Each maps a 300x200
//! window of its own colour, so a journey can click it to give it focus.
//!
//! The owner takes `CLIPBOARD` on the first byte of its copy FIFO, as a user's copy would, and
//! answers `SelectionRequest` for `UTF8_STRING` and `TARGETS` (anything else is refused); the
//! first byte of its exit FIFO makes it exit, which drops the connection so the server clears
//! the selection. The paste client asks for `UTF8_STRING` on the first FIFO byte and logs the
//! result. Log lines: `ready`, `owned`, `served utf8|targets`, `refused`, `pasted TEXT`,
//! `refused`, `timeout`.

use crate::x11::{
    OP_CHANGE_ATTRIBUTES, OP_CONVERT_SELECTION, OP_SEND_EVENT, OP_SET_SELECTION_OWNER, X,
};

use std::io::{self, Write};
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

const SELECTION_REQUEST: u8 = 30;
const SELECTION_NOTIFY: u8 = 31;
const PROPERTY_NOTIFY: u8 = 28;
const PROPERTY_CHANGE: u32 = 1 << 22;
/// Longer text goes in parts of this size.
const PART: usize = 100_000;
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

/// What the paste client logs instead of a text that long clients send in parts.
pub fn long(text: &[u8]) -> String {
    use std::hash::{Hash, Hasher};

    let mut hasher = std::hash::DefaultHasher::new();
    text.hash(&mut hasher);
    format!("long {} {:x}", text.len(), hasher.finish())
}

/// PropertyNotify of `property` on `window`: `Some(deleted)`.
fn property_change(event: &[u8; 32], window: u32, property: u32) -> Option<bool> {
    (event[0] & 0x7f == PROPERTY_NOTIFY && word(event, 4) == window && word(event, 8) == property)
        .then_some(event[16] == 1)
}

/// Text the owner still writes in parts.
struct Parts {
    window: u32,
    property: u32,
    offset: usize,
}

/// A mapped 300x200 window of `color` that owns or requests the selection.
fn holder(x: &mut X, label: &str, color: u32) -> io::Result<u32> {
    let id = x.new_id();
    let root = x.root;
    x.create_window(id, root, (300, 200), 0x2, &[color])?;
    x.set_class(id, label)?;
    x.map(id)?;

    Ok(id)
}

fn on_byte(fifo: &Path) -> mpsc::Receiver<io::Result<()>> {
    let (sender, receiver) = mpsc::channel();
    let fifo = fifo.to_path_buf();
    std::thread::spawn(move || {
        if let Err(mpsc::SendError(Err(error))) = sender.send(crate::x11_clients::wait_byte(&fifo))
        {
            eprintln!("{}: {error}", fifo.display());
        }
    });
    receiver
}

fn received(reader: &mpsc::Receiver<io::Result<()>>) -> io::Result<bool> {
    match reader.try_recv() {
        Ok(result) => result.map(|()| true),
        Err(mpsc::TryRecvError::Empty) => Ok(false),
        Err(mpsc::TryRecvError::Disconnected) => Err(io::ErrorKind::BrokenPipe.into()),
    }
}

/// The FIFOs and log of an [`own`] client.
pub struct Owner<'a> {
    pub copy: &'a Path,
    pub exit: &'a Path,
    pub log: &'a Path,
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

/// Takes CLIPBOARD with `text` on the first copy byte and serves it until the first exit byte.
pub fn own(mut x: X, label: &str, color: u32, owner: &Owner, text: &str) -> io::Result<()> {
    let window = holder(&mut x, label, color)?;
    let (clipboard, utf8, targets) = (
        x.atom("CLIPBOARD")?,
        x.atom("UTF8_STRING")?,
        x.atom("TARGETS")?,
    );
    let incr = x.atom("INCR")?;
    let mut parts: Option<Parts> = None;
    x.sync()?;
    x.set_read_timeout(Some(POLL))?;
    let (copy, stop) = (on_byte(owner.copy), on_byte(owner.exit));
    let mut taken = false;
    let mut out = log_to(owner.log)?;
    out.write_all(b"ready\n")?;

    while !received(&stop)? {
        if !taken && received(&copy)? {
            let body = [window, clipboard, 0].map(u32::to_le_bytes).concat();
            x.request(OP_SET_SELECTION_OWNER, 0, &body)?;
            out.write_all(b"owned\n")?;
            taken = true;
        }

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

        if let Some(sent) = &mut parts
            && property_change(&event, sent.window, sent.property) == Some(true)
        {
            let end = text.len().min(sent.offset + PART);
            let part = &text.as_bytes()[sent.offset..end];
            x.property(sent.window, sent.property, utf8, 8, part)?;
            sent.offset = end;
            if part.is_empty() {
                parts = None;
            }
        }

        if event[0] & 0x7f != SELECTION_REQUEST {
            continue;
        }

        let (requestor, selection, target) = (word(&event, 12), word(&event, 16), word(&event, 20));
        let time = word(&event, 4);

        let property = match word(&event, 24) {
            0 => target,
            property => property,
        };

        let served = if target == utf8 && text.len() > PART {
            let events = [requestor, 0x800, PROPERTY_CHANGE].map(u32::to_le_bytes);
            x.request(OP_CHANGE_ATTRIBUTES, 0, &events.concat())?;
            let length = (text.len() as u32).to_le_bytes();
            x.property(requestor, property, incr, 32, &length)?;
            parts = Some(Parts {
                window: requestor,
                property,
                offset: 0,
            });
            Some("parts")
        } else if target == utf8 {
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
pub fn paste(mut x: X, label: &str, color: u32, fifo: &Path, log: &Path) -> io::Result<()> {
    let window = holder(&mut x, label, color)?;
    let (clipboard, utf8, transfer) = (
        x.atom("CLIPBOARD")?,
        x.atom("UTF8_STRING")?,
        x.atom("STILRA_PASTE")?,
    );
    let incr = x.atom("INCR")?;
    let events = [window, 0x800, PROPERTY_CHANGE].map(u32::to_le_bytes);
    x.request(OP_CHANGE_ATTRIBUTES, 0, &events.concat())?;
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
    let end = stilra_test::Deadline::after(Duration::from_nanos(PASTE_LIMIT_NS));
    x.deadline(end);

    let property = loop {
        if end.remaining().is_zero()
            || stilra_sys::time::monotonic_ns().saturating_sub(start) > PASTE_LIMIT_NS
        {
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

    if property == 0 {
        return out.write_all(b"refused\n");
    }

    // Each read deletes the property, which asks the owner for the next part.
    let value = x.property_value(window, property, true)?;
    if value.as_ref().is_some_and(|(kind, _)| *kind == incr) {
        let mut text = Vec::new();
        loop {
            if end.remaining().is_zero() {
                return out.write_all(b"timeout\n");
            }

            let event = match x.read32() {
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    return out.write_all(b"timeout\n");
                }
                result => result?,
            };
            if property_change(&event, window, property) != Some(false) {
                continue;
            }
            // The change to the announcement itself was read before.
            let Some((_, part)) = x.property_value(window, property, true)? else {
                continue;
            };
            if part.is_empty() {
                break;
            }
            text.extend(part);
        }
        return out.write_all(format!("pasted {}\n", long(&text)).as_bytes());
    }

    let text = value.map_or(String::new(), |(_, bytes)| {
        String::from_utf8_lossy(&bytes).into_owned()
    });

    out.write_all(format!("pasted {text}\n").as_bytes())
}
