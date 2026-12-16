//! Runtime control socket for `stilra`: `$XDG_RUNTIME_DIR/<wayland socket>.stilra-ctl`.
//! Requests are single text lines; see [`command`].

mod command;
pub mod hdr;
use wm_kms::persist;

use std::{
    ffi::OsStr,
    io::{self, Write},
    os::{fd::AsFd, unix::net::UnixListener},
    path::PathBuf,
    time::Duration,
};

use stilra_os::private_socket;
use stilra_sys::event::Poll;

pub const TOKEN: u64 = (1 << 57) + 17;
const LINE_LIMIT: u64 = 512;
const PEER_TIMEOUT: Duration = Duration::from_millis(250);

pub struct Endpoint {
    listener: UnixListener,
    path: PathBuf,
}

impl Endpoint {
    /// The greeter gets no control socket; a failure to bind is logged, not fatal.
    pub fn open(runtime: &OsStr, name: &str, restricted: bool, poll: &Poll) -> Option<Self> {
        let bound = (!restricted).then(|| Self::bind(runtime, name))?;
        bound
            .and_then(|endpoint| endpoint.watch(poll).map(|()| endpoint))
            .inspect_err(|error| stilra_log::warn!("ctl", "control socket unavailable: {error}"))
            .ok()
    }

    /// Binds next to the Wayland socket; a stale file from a dead compositor is replaced.
    pub fn bind(runtime: &OsStr, name: &str) -> io::Result<Self> {
        let path = PathBuf::from(runtime).join(format!("{name}.stilra-ctl"));
        let _ = std::fs::remove_file(&path);
        let listener = private_socket::bind_stream(&path)?;

        Ok(Self { listener, path })
    }

    pub fn watch(&self, poll: &Poll) -> io::Result<()> {
        poll.watch(self.listener.as_fd(), TOKEN)
    }

    /// Answers every waiting client; `handle` gets the request line.
    pub fn serve(&self, mut handle: impl FnMut(&str) -> Result<String, String>) -> io::Result<()> {
        loop {
            let Some(mut stream) = private_socket::accept_owner(&self.listener)? else {
                return Ok(());
            };

            private_socket::bound_peer(&stream, PEER_TIMEOUT)?;
            let reply = private_socket::reply(
                private_socket::read_line(&stream, LINE_LIMIT)
                    .map_err(|error| error.to_string())
                    .and_then(|request| handle(request.trim())),
            );

            // A client that left early is not the compositor's problem.
            let _ = stream.write_all(reply.as_bytes());
        }
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Parses `line` and runs it on `target`. `report` is no `stilra` word: the profile
/// bundler asks for it on the socket and the compositor keeps the last text for crash zips.
pub fn run(target: &mut impl hdr::Target, line: &str) -> Result<String, Refusal> {
    if line == "report" {
        return Ok(target.report());
    }

    match line {
        "issue-facts" => return Ok(target.issue_facts()),
        "issue-report" => return target.issue_report().map_err(Refusal),
        _ => {}
    }

    hdr::handle(target, &command::parse(line)?)
}

/// A refused request; its text is the `err` reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal(pub String);

impl From<String> for Refusal {
    fn from(text: String) -> Self {
        Self(text)
    }
}

impl From<&str> for Refusal {
    fn from(text: &str) -> Self {
        Self(text.to_owned())
    }
}
