//! Optional, unprivileged bridge between two independent logind sessions.
//! Only the render node stays open. No seat, KMS or client fd crosses the socket.
mod record;
mod service;
#[cfg(test)]
mod tests;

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
use wm_kms::Plan;

const DIRECTORY: &str = "/run/stilra-display-keeper";
const SOCKET: &str = "/run/stilra-display-keeper/keeper.sock";
const ORIGINAL: &str = "/run/stilra-display-keeper/original";
const LIMIT: Duration = Duration::from_millis(150);
const HOLD: Duration = Duration::from_secs(5);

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

pub(crate) struct Held {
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
        let framebuffer = u32::from_le_bytes(bytes[..4].try_into().unwrap());
        let mode = u32::from_le_bytes(bytes[4..].try_into().unwrap());
        if framebuffer == 0 || mode == 0 {
            return Err(invalid());
        }
        Ok(Self { framebuffer, mode })
    }
}

/// Bound even a connect stalled on a full Unix socket backlog.
pub(crate) fn prepare(plan: &Plan) -> io::Result<Held> {
    let id = owner()?;
    let request = Original::capture(plan)?;
    let (writer, reader) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("display-keeper".into())
        .spawn(move || {
            let _ = writer.send(connect(id, request));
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
    pub(crate) fn confirm(self, id: u32) -> io::Result<()> {
        let active = Scanout::active(&self.card, self.crtc, self.plane)?;
        if active.framebuffer != id {
            return Err(invalid());
        }
        acknowledge(self.socket, active)
    }
}

fn acknowledge(mut socket: UnixStream, active: Scanout) -> io::Result<()> {
    socket.write_all(&active.bytes())?;
    expect(&mut socket, b'A')
}

/// Takes over the greeter's rollback obligation for the matching connector.
/// `retained` reports whether the neutral frame survived; the first commit
/// keeps the live link either way when the kernel needs no modeset.
pub(crate) fn inherit(plan: &mut Plan) -> bool {
    let Ok((original, neutral)) = lookup() else {
        return false;
    };
    if original.apply(plan).is_err() {
        return false;
    }
    let retained = Scanout::active(&plan.card, plan.crtc, plan.plane).ok() == Some(neutral);
    stilra_log::info!(
        "kms",
        retained = retained,
        "inherited display rollback settings"
    );
    true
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

pub(crate) fn serve() -> ExitCode {
    match service::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("display keeper: {error}");
            ExitCode::FAILURE
        }
    }
}
