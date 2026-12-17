//! Child processes with a hard time limit and partial output kept on expiry.

use std::io::{self, Read};
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Captured {
    /// Exit code, or the negated signal number (Python `returncode`); None when killed on expiry.
    pub status: Option<i32>,
    pub bytes: Vec<u8>,
    pub timed_out: bool,
}

/// Run `command` with stdout captured (stderr discarded) and kill it after `limit`.
pub fn capture(mut command: Command, limit: Duration) -> io::Result<Captured> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stdout = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let bytes = Arc::new(Mutex::new(Vec::new()));
    let done = Arc::new(AtomicBool::new(false));
    let (sink, finished) = (Arc::clone(&bytes), Arc::clone(&done));

    std::thread::spawn(move || {
        let mut chunk = [0u8; 8192];

        while let Ok(read) = stdout.read(&mut chunk) {
            if read == 0 {
                break;
            }

            sink.lock()
                .unwrap_or_else(|e| e.into_inner())
                .extend_from_slice(&chunk[..read]);
        }

        finished.store(true, Ordering::SeqCst);
    });

    let deadline = Instant::now() + limit;
    let mut status = None;

    loop {
        if status.is_none() {
            status = child.try_wait()?;
        }

        if status.is_some() && done.load(Ordering::SeqCst) {
            break;
        }

        if Instant::now() >= deadline {
            let timed_out = status.is_none();

            if timed_out {
                let _ = child.kill();
                let _ = child.wait();
            }

            let bytes = std::mem::take(&mut *bytes.lock().unwrap_or_else(|e| e.into_inner()));

            return Ok(Captured {
                status: None,
                bytes,
                timed_out: true,
            });
        }

        std::thread::sleep(Duration::from_millis(5));
    }

    let code = status.and_then(|s| s.code().or_else(|| s.signal().map(|signal| -signal)));
    let bytes = std::mem::take(&mut *bytes.lock().unwrap_or_else(|e| e.into_inner()));

    Ok(Captured {
        status: code,
        bytes,
        timed_out: false,
    })
}

/// `strerror` text of an I/O error, or its kind name when it carries no OS error.
pub fn strerror(error: &io::Error) -> String {
    let text = error.to_string();

    match text.find(" (os error") {
        Some(at) => text[..at].to_string(),
        None => text,
    }
}

/// The Python exception class name an I/O failure would have had.
pub fn error_class(error: &io::Error) -> &'static str {
    match error.kind() {
        io::ErrorKind::NotFound => "FileNotFoundError",
        io::ErrorKind::PermissionDenied => "PermissionError",
        io::ErrorKind::TimedOut => "TimeoutError",
        _ => "OSError",
    }
}
