//! One running indicator per session: later commands go to it over a Unix socket.

use crate::command::Command;
use std::{
    io::{self, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    time::Duration,
};

use stilra_os::xdg;

/// Socket file name inside the runtime directory.
const SOCKET_NAME: &str = "osd.sock";

/// Longest a client write or a server read may block.
const IO_TIMEOUT: Duration = Duration::from_millis(200);

/// Connect and bind attempts before giving up on a race with another starter.
const ATTEMPTS: usize = 3;

/// The indicator socket that this process serves.
pub struct Server {
    pub listener: UnixListener,
    path: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        // Unlinking first lets the next command start a fresh indicator.
        let _ = std::fs::remove_file(&self.path);
    }
}

impl Server {
    /// Reads every waiting command; invalid lines are reported and skipped.
    pub fn commands(&self) -> Vec<Command> {
        let mut commands = Vec::new();

        while let Ok((mut stream, _)) = self.listener.accept() {
            let mut line = String::new();
            let _ = stream.set_read_timeout(Some(IO_TIMEOUT));

            if stream.read_to_string(&mut line).is_err() {
                continue;
            }

            match Command::from_line(&line) {
                Ok(command) => commands.push(command),
                Err(error) => eprintln!("osd: {error}"),
            }
        }

        commands
    }
}

/// Outcome of looking for a running indicator.
pub enum Claim {
    /// The running indicator took the command.
    Forwarded,
    /// None runs; this process serves the socket.
    Serve(Server),
}

fn socket_path() -> io::Result<PathBuf> {
    xdg::runtime_dir()
        .map(|directory| directory.join(SOCKET_NAME))
        .ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR is not set"))
}

fn forward(path: &PathBuf, command: &Command) -> io::Result<()> {
    let mut stream = UnixStream::connect(path)?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;

    stream.write_all(command.line().as_bytes())
}

/// Sends `command` to the running indicator, or becomes it.
pub fn claim(command: &Command) -> io::Result<Claim> {
    let path = socket_path()?;
    let mut last = io::Error::other("no attempt");

    for _ in 0..ATTEMPTS {
        match forward(&path, command) {
            Ok(()) => return Ok(Claim::Forwarded),
            Err(error) => last = error,
        }

        // A dead indicator leaves its file behind and refuses the connection.
        if last.kind() == io::ErrorKind::ConnectionRefused {
            let _ = std::fs::remove_file(&path);
        }

        match UnixListener::bind(&path) {
            Ok(listener) => {
                listener.set_nonblocking(true)?;

                return Ok(Claim::Serve(Server { listener, path }));
            }
            Err(error) => last = error,
        }
    }

    Err(last)
}
