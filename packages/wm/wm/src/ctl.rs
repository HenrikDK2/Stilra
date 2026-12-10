//! Runtime control socket for `stilra`: `$XDG_RUNTIME_DIR/<wayland socket>.stilra-ctl`.
//! Requests are single text lines; see [`command`].

mod command;
mod hdr;
mod live;
mod live_facts;
mod live_hdr;
pub(crate) mod persist;
pub(crate) mod report;

pub(crate) use live::Live;

use std::{
    ffi::OsStr,
    io::{self, BufRead, BufReader, Read, Write},
    os::{
        fd::AsFd,
        unix::{fs::PermissionsExt, net::UnixListener},
    },
    path::PathBuf,
    time::Duration,
};

use stilra_sys::event::Poll;

pub(crate) const TOKEN: u64 = (1 << 57) + 17;
const LINE_LIMIT: u64 = 512;
const PEER_TIMEOUT: Duration = Duration::from_millis(250);

pub(crate) struct Endpoint {
    listener: UnixListener,
    path: PathBuf,
}

impl Endpoint {
    /// The greeter gets no control socket; a failure to bind is logged, not fatal.
    pub(crate) fn open(runtime: &OsStr, name: &str, restricted: bool, poll: &Poll) -> Option<Self> {
        let bound = (!restricted).then(|| Self::bind(runtime, name))?;
        bound
            .and_then(|endpoint| endpoint.watch(poll).map(|()| endpoint))
            .inspect_err(|error| stilra_log::warn!("ctl", "control socket unavailable: {error}"))
            .ok()
    }

    /// Binds next to the Wayland socket; a stale file from a dead compositor is replaced.
    pub(crate) fn bind(runtime: &OsStr, name: &str) -> io::Result<Self> {
        let path = PathBuf::from(runtime).join(format!("{name}.stilra-ctl"));
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;

        Ok(Self { listener, path })
    }

    pub(crate) fn watch(&self, poll: &Poll) -> io::Result<()> {
        poll.watch(self.listener.as_fd(), TOKEN)
    }

    /// Answers every waiting client; `handle` gets the request line.
    pub(crate) fn serve(
        &self,
        mut handle: impl FnMut(&str) -> Result<String, String>,
    ) -> io::Result<()> {
        loop {
            let mut stream = match self.listener.accept() {
                Ok((stream, _)) => stream,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(error) => return Err(error),
            };

            stream.set_nonblocking(false)?;
            stream.set_read_timeout(Some(PEER_TIMEOUT))?;
            stream.set_write_timeout(Some(PEER_TIMEOUT))?;
            let mut request = String::new();
            let read = BufReader::new((&stream).take(LINE_LIMIT)).read_line(&mut request);

            let reply = match read {
                Ok(_) => match handle(request.trim()) {
                    Ok(text) => format!("ok {text}\n"),
                    Err(text) => format!("err {text}\n"),
                },
                Err(error) => format!("err {error}\n"),
            };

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
pub(crate) fn run(target: &mut impl hdr::Target, line: &str) -> Result<String, String> {
    if line == "report" {
        return Ok(target.report());
    }

    match line {
        "issue-facts" => return Ok(target.issue_facts()),
        "issue-report" => return target.issue_report(),
        _ => {}
    }

    hdr::handle(target, &command::parse(line)?)
}
