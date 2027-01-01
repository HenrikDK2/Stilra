//! Device notices from Samba's root preexec. A short-lived check can exit
//! before journald reads its unit metadata, so the journal is only an audit.
//! The datagram socket lives in a root-only directory.
use std::{
    fs::{self, DirBuilder},
    io,
    os::unix::{
        fs::{DirBuilderExt, MetadataExt},
        net::UnixDatagram,
    },
    path::Path,
    time::Duration,
};
use stilra_os::private_socket;
use stilra_samba_admin::devices::Device;
use stilra_share_guard::defense::Source;

const DIRECTORY: &str = "/run/stilra-share-guard/check";
const MAX_MESSAGE: usize = 256;

pub fn listen() -> io::Result<UnixDatagram> {
    let directory = Path::new(DIRECTORY);
    DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(directory)?;
    let metadata = fs::symlink_metadata(directory)?;
    if !metadata.is_dir() || metadata.uid() != 0 || metadata.mode() & 0o777 != 0o700 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "device notice directory must be root-only",
        ));
    }

    let path = directory.join("notices");
    // A previous guard may have exited without unlinking its socket.
    match fs::remove_file(&path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }

    private_socket::bind_datagram(&path)
}

pub fn send(account: &str, source: Source, notify: bool) -> io::Result<()> {
    send_to(
        &Path::new(DIRECTORY).join("notices"),
        account,
        source,
        notify,
    )
}

fn send_to(path: &Path, account: &str, source: Source, notify: bool) -> io::Result<()> {
    let message = format!(
        "{account}\n{}\n{}\n{}",
        source.ip,
        source.device,
        u8::from(notify)
    );
    if account.contains('\n') || message.len() > MAX_MESSAGE {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    let socket = UnixDatagram::unbound()?;
    // Bound a full receive queue without dropping events during a short burst.
    socket.set_write_timeout(Some(Duration::from_millis(250)))?;
    socket.send_to(message.as_bytes(), path)?;
    Ok(())
}

fn decode(bytes: &[u8]) -> Option<(&str, Source, bool)> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut fields = text.splitn(4, '\n');
    let account = fields.next()?;
    let ip = fields.next()?.parse().ok()?;
    let device = Device::parse(fields.next()?)?;
    let notify = match fields.next()? {
        "0" => false,
        "1" => true,
        _ => return None,
    };
    Some((account, Source { device, ip }, notify))
}

pub fn receive(socket: &UnixDatagram, mut ready: impl FnMut(&str, Source, bool)) -> io::Result<()> {
    let mut buffer = [0; MAX_MESSAGE + 1];
    // Keep serving the other event sources even if connections keep arriving.
    for _ in 0..32 {
        match socket.recv(&mut buffer) {
            Ok(len) if len <= MAX_MESSAGE => {
                if let Some((account, source, notify)) = decode(&buffer[..len]) {
                    ready(account, source, notify);
                }
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn notices_survive_sender_exit_and_oversized_datagrams_are_ignored() {
    let stage =
        stilra_os::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".check-notice-").unwrap();
    let path = stage.path().join("notices");
    let receiver = private_socket::bind_datagram(&path).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
    UnixDatagram::unbound()
        .unwrap()
        .send_to(&[b'x'; MAX_MESSAGE + 2], &path)
        .unwrap();
    let source = Source {
        ip: "192.0.2.3".parse().unwrap(),
        device: Device::Mac([2, 0, 0, 0, 0, 3]),
    };
    send_to(&path, "anna", source, true).unwrap();

    let mut seen = 0;
    receive(&receiver, |account, received, notify| {
        assert_eq!(account, "anna");
        assert_eq!(received.ip, source.ip);
        assert_eq!(received.device, source.device);
        assert!(notify);
        seen += 1;
    })
    .unwrap();
    assert_eq!(seen, 1);
}
