//! RAM bench states beyond the core desktop run: notifications, Files thumbnails, the screenshot
//! editor and an Xwayland client. Each reuses a boot step the journeys already prove.

use crate::session::Desktop;
use std::io;
use std::panic;
use stilra_dbus::testing::ScriptedPeer;
use stilra_dbus::{Message, Type, Value};
use stilra_sys::time::monotonic_ns;

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

/// Poll `check` every 5 ms for up to 20 s (no event exists for logs or files).
pub fn until(what: &str, mut check: impl FnMut() -> bool) -> io::Result<()> {
    let deadline = monotonic_ns() + 20_000_000_000;

    while !check() {
        if monotonic_ns() > deadline {
            return Err(io::Error::other(format!("timed out waiting for {what}")));
        }

        crate::ram::pause(std::time::Duration::from_millis(5));
    }

    Ok(())
}

/// Wait until the compositor log holds `needle` at least `count` times.
pub fn wait_wm_log(desktop: &Desktop, needle: &str, count: usize) -> io::Result<()> {
    until(needle, || {
        desktop.log_tail("wm.log", 1 << 22).matches(needle).count() >= count
    })
}

/// `count` notifications through `Notify` on the session bus; each is answered with an id.
pub fn notify(desktop: &Desktop, count: usize) -> io::Result<()> {
    let address = format!("unix:path={}", desktop.dir.runtime.join("bus").display());
    panic::catch_unwind(panic::AssertUnwindSafe(|| {
        let mut peer = ScriptedPeer::connect(&address);

        for index in 0..count {
            let body = vec![
                Value::String("RAM bench".into()),
                Value::U32(0),
                Value::String(String::new()),
                Value::String(format!("Notification {index}")),
                Value::String("Memory sample".into()),
                Value::Array(Type::Basic('s'), Vec::new()),
                Value::dict_sv(Vec::new()),
                Value::I32(60_000),
            ];
            let serial = peer
                .bus
                .send(Message::call(NAME, PATH, NAME, "Notify", body))
                .expect("send Notify");
            peer.reply(serial);
        }
    }))
    .map_err(|_| io::Error::other("Notify was not answered"))
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;

    for byte in bytes {
        crc ^= u32::from(*byte);

        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }

    !crc
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let mut body = kind.to_vec();
    body.extend(data);
    out.extend(&body);
    out.extend(crc32(&body).to_be_bytes());
}

/// A 64x64 solid-colour PNG (stored deflate); generated, never kept in git.
pub fn solid_png(red: u8, green: u8, blue: u8) -> Vec<u8> {
    const SIDE: usize = 64;
    let mut row = vec![0];

    for _ in 0..SIDE {
        row.extend([red, green, blue]);
    }

    let raw = row.repeat(SIDE);

    let (mut low, mut high) = (1u32, 0u32);

    for byte in &raw {
        low = (low + u32::from(*byte)) % 65521;
        high = (high + low) % 65521;
    }

    let mut zlib = vec![0x78, 0x01, 1];
    zlib.extend((raw.len() as u16).to_le_bytes());
    zlib.extend((!(raw.len() as u16)).to_le_bytes());
    zlib.extend(&raw);
    zlib.extend(((high << 16) | low).to_be_bytes());
    let mut header = Vec::new();
    header.extend((SIDE as u32).to_be_bytes());
    header.extend((SIDE as u32).to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    chunk(&mut png, b"IHDR", &header);
    chunk(&mut png, b"IDAT", &zlib);
    chunk(&mut png, b"IEND", &[]);

    png
}

/// 32 generated photos in the case home; the path inside the sandbox.
pub fn photos(desktop: &Desktop) -> io::Result<&'static str> {
    let dir = desktop.dir.home.join("photos");
    std::fs::create_dir_all(&dir)?;

    for index in 0..32u8 {
        std::fs::write(
            dir.join(format!("{index:02}.png")),
            solid_png(235, index, 161),
        )?;
    }

    Ok("/home/journey/photos")
}
