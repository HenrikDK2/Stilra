//! Only a render-node open is kept alive to avoid DRM lastclose.
//! VT restoration and device control remain entirely with logind.

use super::{HOLD, LIMIT, ORIGINAL, Original, SOCKET, Scanout, invalid, owner, uid};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::{
        fs::{FileTypeExt, MetadataExt, PermissionsExt},
        net::UnixStream,
    },
    time::Duration,
};
use stilra_sys::{event::Timer, peercred, time::monotonic_ns};

fn render(card: u8) -> io::Result<File> {
    let device = fs::canonicalize(format!("/sys/class/drm/card{card}/device"))?;
    for entry in fs::read_dir(device.join("drm"))? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(number) = name
            .to_str()
            .and_then(|s| s.strip_prefix("renderD"))
            .and_then(|n| n.parse::<u8>().ok())
        else {
            continue;
        };
        if !(128..192).contains(&number) {
            continue;
        }
        let node = File::open(format!("/dev/dri/renderD{number}"))?;
        let stat = node.metadata()?;
        if stat.file_type().is_char_device()
            && stat.rdev() == (226 << 8) + u64::from(number)
            && fs::canonicalize(format!("/sys/class/drm/renderD{number}/device"))? == device
        {
            return Ok(node);
        }
    }
    Err(invalid())
}

fn publish((original, active): (Original, Scanout)) -> io::Result<()> {
    let mut file = File::create_new(ORIGINAL)?;
    file.write_all(&monotonic_ns().to_le_bytes())?;
    file.write_all(&original.bytes())?;
    file.write_all(&active.bytes())?;
    file.set_permissions(fs::Permissions::from_mode(0o644))
}

pub(super) fn exchange<T>(
    mut stream: UnixStream,
    greeter: u32,
    open: impl FnOnce(u8) -> io::Result<T>,
    save: impl FnOnce((Original, Scanout)) -> io::Result<()>,
) -> io::Result<T> {
    if peercred::peer_credentials(&stream)?.uid != greeter {
        return Err(invalid());
    }
    stream.set_read_timeout(Some(LIMIT))?;
    stream.set_write_timeout(Some(LIMIT))?;
    let mut bytes = [0; Original::SIZE];
    stream.read_exact(&mut bytes)?;
    let original = Original::parse(bytes)?;
    let node = open(original.card)?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.write_all(b"R")?;
    let mut ids = [0; 8];
    stream.read_exact(&mut ids)?;
    save((original, Scanout::parse(ids)?))?;
    stream.write_all(b"A")?;
    Ok(node)
}

fn handle(stream: UnixStream, greeter: u32) -> io::Result<()> {
    let _node = exchange(stream, greeter, render, publish)?;
    eprintln!("display keeper holding render node");
    Timer::sleep(HOLD)
}

fn accept_next(next: io::Result<UnixStream>) -> io::Result<Option<UnixStream>> {
    match next {
        Ok(stream) => Ok(Some(stream)),
        Err(e) if matches!(e.raw_os_error(), Some(9 | 22 | 88)) => Err(e),
        Err(e) if matches!(e.raw_os_error(), Some(12 | 23 | 24)) => {
            eprintln!("display keeper accept resource limit: {e}");
            if let Err(e) = Timer::sleep(Duration::from_millis(50)) {
                eprintln!("display keeper accept backoff: {e}");
            }
            Ok(None)
        }
        Err(e) => {
            eprintln!("display keeper accept failed: {e}");
            Ok(None)
        }
    }
}

pub(super) fn run() -> io::Result<()> {
    if peercred::effective_uid() != owner()? {
        return Err(invalid());
    }
    let greeter = uid("greeter")?;
    for path in [ORIGINAL, SOCKET] {
        if let Err(e) = fs::remove_file(path)
            && e.kind() != io::ErrorKind::NotFound
        {
            return Err(e);
        }
    }

    for stream in stilra_os_api::private_socket::bind_group_stream(SOCKET.as_ref())?.incoming() {
        let Some(stream) = accept_next(stream)? else {
            continue;
        };
        if let Err(e) = handle(stream, greeter) {
            eprintln!("display keeper refused handoff: {e}")
        }

        if let Err(e) = fs::remove_file(ORIGINAL)
            && e.kind() != io::ErrorKind::NotFound
        {
            eprintln!("display keeper cannot withdraw the record: {e}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]
    use super::*;

    #[test]
    fn transient_accept_error_is_skipped_and_fatal_error_propagates() {
        let transient = io::Error::new(io::ErrorKind::ConnectionAborted, "transient");
        assert!(accept_next(Err(transient)).unwrap().is_none());

        let fatal = io::Error::from_raw_os_error(9); // EBADF
        assert!(accept_next(Err(fatal)).is_err());
    }
}
