//! Named pipe rendezvous between the harness and a process in the sandbox.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const STEP: Duration = Duration::from_secs(10);

/// A named pipe the harness and a sandbox process rendezvous on.
pub struct Fifo(PathBuf);

impl Fifo {
    pub fn create(path: &Path) -> io::Result<Self> {
        let status = Command::new("mkfifo").arg(path).status()?;

        if !status.success() {
            return Err(io::Error::other(format!("mkfifo {}", path.display())));
        }

        Ok(Self(path.to_owned()))
    }

    /// Block until the other side writes; its text. Fails after `STEP`.
    pub fn read(&self) -> io::Result<String> {
        let path = self.0.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let mut text = String::new();
            let result = fs::File::open(path).and_then(|mut file| file.read_to_string(&mut text));
            let _ = sender.send(result.map(|_| text));
        });

        receiver
            .recv_timeout(STEP)
            .map_err(|_| io::Error::other(format!("nothing written to {}", self.0.display())))?
    }

    /// Block until the other side reads, then write `text`. Fails after `STEP`.
    pub fn write(&self, text: &str) -> io::Result<()> {
        let path = self.0.clone();
        let text = text.to_owned();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = fs::OpenOptions::new()
                .write(true)
                .open(path)
                .and_then(|mut file| file.write_all(text.as_bytes()));
            let _ = sender.send(result);
        });

        receiver
            .recv_timeout(STEP)
            .map_err(|_| io::Error::other(format!("nobody read {}", self.0.display())))?
    }
}
