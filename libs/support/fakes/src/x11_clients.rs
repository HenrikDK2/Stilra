//! The four raw X11 clients of the Xwayland and window journeys, run in-process: `activate`,
//! `buttons`, `cursor` and `dri3`.

use crate::x11::{
    ATOM_CARDINAL, OP_CHANGE_ATTRIBUTES, OP_CREATE_GLYPH_CURSOR, OP_OPEN_FONT, OP_SEND_EVENT, X,
};

use std::io::{self, Read, Write};
use std::path::Path;

const CW_BACK_PIXEL: u32 = 0x2;
const CW_EVENT_MASK: u32 = 0x800;
const CW_CURSOR: u32 = 0x4000;
const BUTTON_PRESS_RELEASE: u32 = 12;
const LEFT_PTR: u16 = 68;
const HAND2: u16 = 60;
const RED: u32 = 0xFF0000;
const GREEN: u32 = 0x00FF00;
const BLUE: u32 = 0x0000FF;
/// SubstructureNotify | SubstructureRedirect on the root, as the EWMH client message requires.
const ROOT_MESSAGE_MASK: u32 = 0x180000;
const CLIENT_MESSAGE: u8 = 33;
const SOURCE_APPLICATION: u32 = 1;

pub(crate) fn wait_byte(fifo: &Path) -> io::Result<()> {
    byte_before(fifo, stilra_test::Deadline::after(crate::bus::TIMEOUT))
}

fn byte_before(fifo: &Path, end: stilra_test::Deadline) -> io::Result<()> {
    use std::os::fd::AsFd;
    use std::os::unix::fs::OpenOptionsExt;
    let mut reader = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(stilra_sys::syscall::O_NONBLOCK)
        .open(fifo)?;
    let left = end.remaining();
    if left.is_zero() || !stilra_sys::event::wait_readable(reader.as_fd(), left)? {
        return Err(io::ErrorKind::TimedOut.into());
    }
    reader.read_exact(&mut [0])
}

/// A 300x200 window of `color`, named `label`, not yet mapped.
fn window(x: &mut X, label: &str, color: u32) -> io::Result<u32> {
    let id = x.new_id();
    let root = x.root;
    x.create_window(id, root, (300, 200), CW_BACK_PIXEL, &[color])?;
    x.set_class(id, label)?;

    Ok(id)
}

/// Maps a white window, then on the first FIFO byte asks to activate it with the EWMH
/// `_NET_ACTIVE_WINDOW` request, as Steam does. The second FIFO byte ends the client.
pub fn activate(mut x: X, label: &str, fifo: &Path) -> io::Result<()> {
    let white = x.white;
    let id = window(&mut x, label, white)?;
    let pid = std::process::id().to_le_bytes();
    let pid_atom = x.atom("_NET_WM_PID")?;
    x.property(id, pid_atom, ATOM_CARDINAL, 32, &pid)?;
    x.map(id)?;
    let active = x.atom("_NET_ACTIVE_WINDOW")?;
    wait_byte(fifo)?;
    x.request(OP_SEND_EVENT, 0, &activation_message(x.root, id, active))?;
    x.sync()?;

    wait_byte(fifo)
}

/// Body of the SendEvent request carrying the activation client message.
pub fn activation_message(root: u32, window: u32, active: u32) -> Vec<u8> {
    let mut body = root.to_le_bytes().to_vec();
    body.extend(ROOT_MESSAGE_MASK.to_le_bytes());
    body.extend([CLIENT_MESSAGE, 32, 0, 0]);

    for word in [window, active, SOURCE_APPLICATION, 0, 0, 0, 0] {
        body.extend(word.to_le_bytes());
    }

    body
}

/// A window on a pointer-button log: core events on the window and XInput2 raw events on the
/// root. `bare` records raw keys as well and never maps a window.
pub fn buttons(mut x: X, label: &str, log: &Path, bare: bool) -> io::Result<()> {
    let id = x.new_id();
    let (root, white) = (x.root, x.white);
    let mask = CW_BACK_PIXEL | CW_EVENT_MASK;
    x.create_window(id, root, (300, 200), mask, &[white, BUTTON_PRESS_RELEASE])?;
    x.set_class(id, label)?;
    let (present, xi) = x.extension("XInputExtension")?;

    if !present {
        return Err(io::Error::other("XInputExtension missing"));
    }

    x.request(xi, 47, &[2, 0, 0, 0])?;
    x.reply()?;
    x.request(xi, 46, &select_raw(root, bare))?;

    if !bare {
        x.map(id)?;
    }

    x.sync()?;
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)?;
    out.write_all(b"ready\n")?;

    while let Some(line) = next_line(&mut x)? {
        out.write_all(line.as_bytes())?;
    }

    Ok(())
}

/// XISelectEvents body: master pointer devices, raw button events and with `keys` raw keys.
pub fn select_raw(root: u32, keys: bool) -> Vec<u8> {
    let mut body = root.to_le_bytes().to_vec();
    body.extend([1, 0, 0, 0, 1, 0, 1, 0]);
    body.extend([0, if keys { 0xE0 } else { 0x80 }, 1, 0]);

    body
}

/// The log line of the next relevant event, or None when the server closes the connection.
fn next_line(x: &mut X) -> io::Result<Option<String>> {
    loop {
        let event = match x.read32() {
            Ok(event) => event,
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(error) => return Err(error),
        };

        if let Some(line) = describe(&event) {
            return Ok(Some(line));
        }
    }
}

/// `raw press N`, `rawkey release N`, `core press N`, as the Python client logs them.
pub fn describe(event: &[u8; 32]) -> Option<String> {
    let kind = event[0] & 0x7F;

    match kind {
        35 => {
            let detail = u32::from_le_bytes([event[16], event[17], event[18], event[19]]);

            match u16::from_le_bytes([event[8], event[9]]) {
                15 => Some(format!("raw press {detail}\n")),
                16 => Some(format!("raw release {detail}\n")),
                13 => Some(format!("rawkey press {detail}\n")),
                14 => Some(format!("rawkey release {detail}\n")),
                _ => None,
            }
        }
        4 => Some(format!("core press {}\n", event[1])),
        5 => Some(format!("core release {}\n", event[1])),
        _ => None,
    }
}

/// With `bare` a green window that never sets a cursor. Otherwise a white window showing the
/// arrow with a red 150x200 child carrying the `hand2` glyph cursor. Ends on a FIFO byte.
pub fn cursor(mut x: X, label: &str, fifo: &Path, bare: bool) -> io::Result<()> {
    if bare {
        let id = window(&mut x, label, GREEN)?;
        x.map(id)?;
        x.sync()?;

        return wait_byte(fifo);
    }

    let white = x.white;
    let parent = window(&mut x, label, white)?;
    let (font, hand, arrow, child) = (x.new_id(), x.new_id(), x.new_id(), x.new_id());
    let mut open = font.to_le_bytes().to_vec();
    open.extend([6, 0, 0, 0]);
    open.extend(b"cursor");
    x.request(OP_OPEN_FONT, 0, &open)?;

    // The source glyph and its mask are consecutive characters of the cursor font.
    for (id, glyph) in [(hand, HAND2), (arrow, LEFT_PTR)] {
        x.request(OP_CREATE_GLYPH_CURSOR, 0, &glyph_cursor(id, font, glyph))?;
    }

    let mut set = parent.to_le_bytes().to_vec();
    set.extend(CW_CURSOR.to_le_bytes());
    set.extend(arrow.to_le_bytes());
    x.request(OP_CHANGE_ATTRIBUTES, 0, &set)?;
    x.create_window(
        child,
        parent,
        (150, 200),
        CW_BACK_PIXEL | CW_CURSOR,
        &[RED, hand],
    )?;
    x.map(parent)?;
    x.map(child)?;
    x.sync()?;

    wait_byte(fifo)
}

/// CreateGlyphCursor body: black on white from `glyph` and its mask `glyph + 1`.
pub fn glyph_cursor(id: u32, font: u32, glyph: u16) -> Vec<u8> {
    let mut body = Vec::new();

    for word in [id, font, font] {
        body.extend(word.to_le_bytes());
    }

    body.extend(glyph.to_le_bytes());
    body.extend((glyph + 1).to_le_bytes());

    for channel in [0u16, 0, 0, 65535, 65535, 65535] {
        body.extend(channel.to_le_bytes());
    }

    body
}

/// Maps a blue window, writes `dri3=1|0` to `result` by QueryExtension, ends on a FIFO byte.
pub fn dri3(mut x: X, label: &str, fifo: &Path, result: &Path) -> io::Result<()> {
    let id = window(&mut x, label, BLUE)?;
    x.map(id)?;
    let (present, _) = x.extension("DRI3")?;
    std::fs::write(result, format!("dri3={}\n", u8::from(present)))?;

    wait_byte(fifo)
}

#[test]
fn absent_fifo_writer_times_out() {
    let root = stilra_test::Sandbox::new("x11-fifo");
    let path = root.join("fifo");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(
        byte_before(
            &path,
            stilra_test::Deadline::after(std::time::Duration::ZERO)
        )
        .unwrap_err()
        .kind(),
        io::ErrorKind::TimedOut
    );
}

#[test]
fn short_input_expires_with_a_writer_still_open() {
    use std::io::Write;
    let root = stilra_test::Sandbox::new("short-x11");
    let path = root.join("fifo");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    let mut held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    held.write_all(b"x").unwrap();
    wait_byte(&path).unwrap();
    let end = stilra_test::Deadline::after(std::time::Duration::from_millis(20));
    assert_eq!(
        byte_before(&path, end).unwrap_err().kind(),
        io::ErrorKind::TimedOut
    );
}
