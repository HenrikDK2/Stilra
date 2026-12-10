//! Frame dumps and child exit codes of a benchmark session: PPM reading, waiting for the
//! compositor's atomic rename of a dump (polled; std has no inotify), exit status of a client
//! the session owns.

use crate::common::Result;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// An eight-bit binary PPM (P6) frame.
pub struct Ppm {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl Ppm {
    /// Width, height and depth come from the header; exactly one whitespace byte ends it.
    pub fn parse(bytes: &[u8]) -> Result<Ppm> {
        if bytes.get(..2) != Some(b"P6") {
            return Err("not a P6 PPM".into());
        }

        let mut fields = Vec::new();
        let mut at = 2;

        while fields.len() < 3 {
            while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
                at += 1;
            }

            let start = at;

            while bytes.get(at).is_some_and(|b| !b.is_ascii_whitespace()) {
                at += 1;
            }

            let text = std::str::from_utf8(&bytes[start..at]).map_err(|e| e.to_string())?;
            fields.push(
                text.parse::<usize>()
                    .map_err(|e| format!("PPM header: {e}"))?,
            );
        }

        let (width, height, maxval) = (fields[0], fields[1], fields[2]);
        let data = bytes.get(at + 1..).ok_or("PPM has no pixels")?.to_vec();

        if maxval != 255 || data.len() != width * height * 3 {
            return Err(format!(
                "unsupported PPM {width}x{height} max {maxval}, {} bytes",
                data.len()
            ));
        }

        Ok(Ppm {
            width,
            height,
            data,
        })
    }

    pub fn pixel(&self, x: usize, y: usize) -> Result<[u8; 3]> {
        if x >= self.width || y >= self.height {
            return Err(format!(
                "pixel {x},{y} outside {}x{}",
                self.width, self.height
            ));
        }

        let at = (y * self.width + x) * 3;

        Ok([self.data[at], self.data[at + 1], self.data[at + 2]])
    }
}

/// Ask the compositor for a frame dump (SIGUSR1) and wait for the renamed file.
pub fn dump(wm_pid: u32, path: &Path) -> Result<Ppm> {
    let _ = std::fs::remove_file(path);
    signal(wm_pid, "USR1")?;
    let deadline = Instant::now() + Duration::from_secs(30);

    while !path.exists() {
        if Instant::now() > deadline {
            return Err(format!("no frame dump at {}", path.display()));
        }

        std::thread::sleep(Duration::from_millis(1));
    }

    Ppm::parse(&std::fs::read(path).map_err(|e| e.to_string())?)
}

pub fn signal(pid: u32, name: &str) -> Result<()> {
    let status = Command::new("kill")
        .args([&format!("-{name}"), &pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("kill: {e}"))?;

    status
        .success()
        .then_some(())
        .ok_or(format!("kill -{name} {pid} failed"))
}

/// Wait status of a child of this process that nobody has reaped yet: polls its zombie's
/// `/proc/PID/stat` (field 52, `exit_code`). Zero means exited successfully.
pub fn wait_exit(pid: u32, timeout: Duration) -> Result<i32> {
    let deadline = Instant::now() + timeout;

    loop {
        let text = std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .map_err(|e| format!("pid {pid}: {e}"))?;
        let rest = text.rsplit_once(") ").ok_or("bad stat")?.1;
        let fields: Vec<&str> = rest.split_whitespace().collect();

        if fields.first() == Some(&"Z") {
            return fields
                .get(49)
                .and_then(|v| v.parse().ok())
                .ok_or("no exit_code".into());
        }

        if Instant::now() > deadline {
            return Err(format!("pid {pid} did not exit"));
        }

        std::thread::sleep(Duration::from_millis(2));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_reads_header_and_pixels() {
        let ppm = Ppm::parse(b"P6\n2 1\n255\n\xff\x00\x00\x00\x00\x20").unwrap();

        assert_eq!((ppm.width, ppm.height), (2, 1));
        assert_eq!(ppm.pixel(1, 0).unwrap(), [0, 0, 0x20]);
        assert!(ppm.pixel(2, 0).is_err());
    }

    #[test]
    fn pixel_bytes_that_look_like_whitespace_stay_data() {
        let ppm = Ppm::parse(b"P6 1 1 255\n\n \t").unwrap();

        assert_eq!(ppm.pixel(0, 0).unwrap(), [b'\n', b' ', b'\t']);
    }

    #[test]
    fn exit_status_of_a_reaped_child_is_readable() {
        let mut child = Command::new("true").spawn().unwrap();
        let pid = child.id();
        let status = wait_exit(pid, Duration::from_secs(5)).unwrap();

        assert_eq!(status, 0);
        child.wait().unwrap();
    }
}
