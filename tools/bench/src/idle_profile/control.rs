//! The compositor profile socket transport shared by dumps and small memory checkpoints.

use crate::common::Result;
use std::fs;
use std::os::unix::{fs::DirBuilderExt, net::UnixDatagram};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

pub fn request(runtime: &Path, display: &str, command: &str) -> Result<String> {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
    let scratch = runtime.join(format!("pf{}-{serial}", std::process::id()));
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&scratch)
        .map_err(|e| e.to_string())?;
    let result = (|| {
        let channel = UnixDatagram::bind(scratch.join("s")).map_err(|e| e.to_string())?;
        let timeout = Some(Duration::from_secs(15));
        channel
            .set_read_timeout(timeout)
            .and_then(|()| channel.set_write_timeout(timeout))
            .map_err(|e| e.to_string())?;
        channel
            .connect(runtime.join(format!("{display}.profile")))
            .map_err(|e| format!("profile socket: {e}"))?;
        channel
            .send(command.as_bytes())
            .map_err(|e| e.to_string())?;
        let mut reply = [0u8; 8192];
        let size = channel
            .recv(&mut reply)
            .map_err(|e| format!("profile reply: {e}"))?;
        let text = String::from_utf8_lossy(&reply[..size]);

        if text == "ok" {
            Ok(String::new())
        } else {
            text.strip_prefix("ok ")
                .map(str::to_owned)
                .ok_or_else(|| format!("profile: {text}"))
        }
    })();
    let _ = fs::remove_dir_all(&scratch);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture_io::Scratch;

    #[test]
    fn profile_control_waits_for_the_reply_and_preserves_errors() {
        let root = Scratch::new("pc").unwrap();
        let server = UnixDatagram::bind(root.path().join("wl.profile")).unwrap();
        let worker = std::thread::spawn(move || {
            for answer in ["ok /capture/memory-stats-1.json", "error profiling is off"] {
                let mut buffer = [0; 128];
                let (size, peer) = server.recv_from(&mut buffer).unwrap();
                assert_eq!(&buffer[..size], b"memory-stats 1 /capture");
                server
                    .send_to(answer.as_bytes(), peer.as_pathname().unwrap())
                    .unwrap();
            }
        });
        assert_eq!(
            request(root.path(), "wl", "memory-stats 1 /capture").unwrap(),
            "/capture/memory-stats-1.json"
        );
        assert!(
            request(root.path(), "wl", "memory-stats 1 /capture")
                .unwrap_err()
                .contains("profiling is off")
        );
        worker.join().unwrap();
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }
}
