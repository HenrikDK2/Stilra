//! Optional, unprivileged bridge between two independent logind sessions.
//! Only the render node stays open. No seat, KMS or client fd crosses the socket.
#[cfg(test)]
mod hdr_tests;
mod record;
mod service;
#[cfg(test)]
mod tests;

use crate::Plan;
use record::Original;
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::{fs::MetadataExt, net::UnixStream},
    process::ExitCode,
    sync::mpsc,
    time::Duration,
};
use stilra_sys::{peercred, time::monotonic_ns};
use stilra_sys_display::drm;

const DIRECTORY: &str = "/run/stilra-display-keeper";
const SOCKET: &str = "/run/stilra-display-keeper/keeper.sock";
const ORIGINAL: &str = "/run/stilra-display-keeper/original";
const LIMIT: Duration = Duration::from_millis(150);
const HOLD: Duration = Duration::from_secs(5);
/// DRM ids stay below 2^31, so the record's mode id carries this spare bit:
/// the neutral framebuffer holds the greeter's last presented picture.
const CONTENT: u32 = 1 << 31;

/// Little-endian words of a record field.
fn words<const N: usize>(bytes: &[u8]) -> [u32; N] {
    let mut words = [0; N];

    for (word, chunk) in words.iter_mut().zip(bytes.as_chunks::<4>().0) {
        *word = u32::from_le_bytes(*chunk);
    }

    words
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid display handoff")
}

fn uid(name: &str) -> io::Result<u32> {
    stilra_login::Accounts::local()?
        .uid(name)
        .filter(|id| *id != 0)
        .ok_or_else(invalid)
}

fn owner() -> io::Result<u32> {
    let dir = fs::symlink_metadata(DIRECTORY)?;
    let id = uid("stilra-display-keeper")?;
    if dir.is_dir() && dir.mode() & 0o022 == 0 && dir.uid() == id {
        Ok(id)
    } else {
        Err(invalid())
    }
}

/// The keeper's promise to hold the display until [`Held::confirm`].
pub struct Held {
    socket: UnixStream,
    card: drm::Card,
    crtc: u32,
    plane: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Scanout {
    framebuffer: u32,
    mode: u32,
}

impl Scanout {
    fn active(card: &drm::Card, crtc: u32, plane: u32) -> io::Result<Self> {
        let display = card.properties(crtc, drm::CRTC)?;
        let primary = card.properties(plane, drm::PLANE)?;
        if primary.get("CRTC_ID").map(|p| p.value) != Some(u64::from(crtc)) {
            return Err(invalid());
        }
        let id = |p: Option<&drm::Property>| {
            p.and_then(|v| u32::try_from(v.value).ok())
                .filter(|v| *v != 0)
                .ok_or_else(invalid)
        };
        Ok(Self {
            framebuffer: id(primary.get("FB_ID"))?,
            mode: id(display.get("MODE_ID"))?,
        })
    }

    fn bytes(self) -> [u8; 8] {
        let mut bytes = [0; 8];
        bytes[..4].copy_from_slice(&self.framebuffer.to_le_bytes());
        bytes[4..].copy_from_slice(&self.mode.to_le_bytes());
        bytes
    }

    fn parse(bytes: [u8; 8]) -> io::Result<Self> {
        let [framebuffer, mode] = words(&bytes);
        if framebuffer == 0 || mode == 0 {
            return Err(invalid());
        }
        Ok(Self { framebuffer, mode })
    }

    fn marked(self, content: bool) -> Self {
        let mode = self.mode | if content { CONTENT } else { 0 };
        Self { mode, ..self }
    }

    /// The scanout to compare with the plane, and the content bit bound to it.
    fn split(self) -> (Self, bool) {
        let mode = self.mode & !CONTENT;
        (Self { mode, ..self }, self.mode & CONTENT != 0)
    }
}

/// Asks the keeper to hold the display that `plan` drives. The wait is bounded, even
/// for a connect stalled on a full Unix socket backlog.
pub fn prepare(plan: &Plan) -> io::Result<Held> {
    let id = owner()?;
    let request = Original::capture(plan)?;
    let (writer, reader) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("display-keeper".into())
        .spawn(move || {
            // Nobody listens once the wait below timed out; the socket then just closes.
            if writer.send(connect(id, request)).is_err() {
                stilra_log::warn!("kms", "display keeper answered too late");
            }
        })?;
    let socket = reader
        .recv_timeout(LIMIT)
        .map_err(|_| io::ErrorKind::TimedOut)??;
    Ok(Held {
        socket,
        card: plan.card.clone(),
        crtc: plan.crtc,
        plane: plan.plane,
    })
}

fn connect(id: u32, request: Original) -> io::Result<UnixStream> {
    let mut socket = UnixStream::connect(SOCKET)?;
    if peercred::peer_credentials(&socket)?.uid != id {
        return Err(invalid());
    }
    socket.set_read_timeout(Some(LIMIT))?;
    socket.set_write_timeout(Some(LIMIT))?;
    socket.write_all(&request.bytes())?;
    expect(&mut socket, b'R')?;
    Ok(socket)
}

fn expect(socket: &mut UnixStream, expected: u8) -> io::Result<()> {
    let mut actual = [0];
    socket.read_exact(&mut actual)?;
    if actual[0] == expected {
        Ok(())
    } else {
        Err(invalid())
    }
}

impl Held {
    /// Publish only once the neutral frame is ready for the next master.
    /// `content` marks a frame copied from the greeter's own presented picture.
    pub fn confirm(self, id: u32, content: bool) -> io::Result<()> {
        let active = Scanout::active(&self.card, self.crtc, self.plane)?;
        if active.framebuffer != id || active.mode & CONTENT != 0 {
            return Err(invalid());
        }
        acknowledge(self.socket, active.marked(content))
    }
}

fn acknowledge(mut socket: UnixStream, active: Scanout) -> io::Result<()> {
    socket.write_all(&active.bytes())?;
    expect(&mut socket, b'A')
}

/// Takes over the greeter's rollback obligation for the matching connector.
/// `retained` reports whether the neutral frame survived; the first commit
/// keeps the live link either way when the kernel needs no modeset.
/// `Some(true)` only when that same frame still shows the greeter's picture.
pub fn inherit(plan: &mut Plan) -> Option<bool> {
    let (original, recorded) = match lookup() {
        Ok(found) => found,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
        Err(error) => {
            stilra_log::warn!("kms", "display rollback inheritance rejected: {error}");
            return None;
        }
    };

    if let Err(error) = original.apply(plan) {
        stilra_log::warn!("kms", "display rollback inheritance rejected: {error}");
        return None;
    }

    let (neutral, content) = recorded.split();
    let retained = match Scanout::active(&plan.card, plan.crtc, plan.plane) {
        Ok(active) => active == neutral,
        Err(error) => {
            stilra_log::warn!("kms", "reading the inherited scanout: {error}");
            false
        }
    };
    stilra_log::info!(
        "kms",
        retained = retained,
        content = content,
        "inherited display rollback settings"
    );
    Some(showing(retained, content))
}

/// The session may skip its black reveal only over the greeter's own picture.
fn showing(retained: bool, content: bool) -> bool {
    retained && content
}

fn lookup() -> io::Result<(Original, Scanout)> {
    let stat = fs::symlink_metadata(ORIGINAL)?;
    if !stat.file_type().is_file()
        || stat.uid() != owner()?
        || stat.mode() & 0o022 != 0
        || stat.len() != Original::SIZE as u64 + 16
    {
        return Err(invalid());
    }
    let bytes = fs::read(ORIGINAL)?;
    let (saved, active) = bytes
        .split_at_checked(8 + Original::SIZE)
        .ok_or_else(invalid)?;
    Ok((
        Original::fresh(saved, monotonic_ns())?,
        Scanout::parse(active.try_into().map_err(|_| invalid())?)?,
    ))
}

/// Runs the keeper process until its socket fails.
pub fn serve() -> ExitCode {
    match service::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("display keeper: {error}");
            ExitCode::FAILURE
        }
    }
}
