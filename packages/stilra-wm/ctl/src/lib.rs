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
const MAX_PEERS_PER_TURN: usize = 8;
const TURN_BUDGET: Duration = PEER_TIMEOUT;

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

    /// Answers waiting clients within a bounded per-turn budget; `handle` gets the request line.
    /// Transient accept/peer setup errors are logged so one bad client never kills the compositor.
    pub fn serve(&self, mut handle: impl FnMut(&str) -> Result<String, String>) -> io::Result<()> {
        let started = stilra_sys::time::instant();

        for _ in 0..MAX_PEERS_PER_TURN {
            let elapsed = stilra_sys::time::instant().saturating_duration_since(started);
            let Some(remaining) = TURN_BUDGET.checked_sub(elapsed) else {
                break;
            };
            if remaining.is_zero() {
                break;
            }

            let mut stream = match private_socket::accept_owner(&self.listener) {
                Ok(Some(stream)) => stream,
                Ok(None) => return Ok(()),
                Err(error) => {
                    stilra_log::warn!("ctl", "control socket accept failed: {error}");
                    return Ok(());
                }
            };

            if let Err(error) = private_socket::bound_peer(&stream, remaining.min(PEER_TIMEOUT)) {
                stilra_log::warn!("ctl", "control socket peer setup failed: {error}");
                continue;
            }

            let reply = private_socket::reply(
                private_socket::read_line(&stream, LINE_LIMIT)
                    .map_err(|error| error.to_string())
                    .and_then(|request| handle(request.trim())),
            );

            // A client that left early is not the compositor's problem.
            let _ = stream.write_all(reply.as_bytes());
        }

        Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::{fs::PermissionsExt, net::UnixStream};

    #[test]
    fn serve_bounds_turn_time_across_stalled_peers_and_recovers() {
        let dir = std::env::temp_dir().join(format!("stilra-ctl-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();

        let endpoint = Endpoint::bind(dir.as_os_str(), "wayland-0").unwrap();
        let sock = dir.join("wayland-0.stilra-ctl");

        // Connect three stalled peers that never send a line, plus one early-disconnect peer.
        let stalled: Vec<_> = (0..3)
            .map(|_| UnixStream::connect(&sock).unwrap())
            .collect();
        drop(UnixStream::connect(&sock).unwrap());

        let started = stilra_sys::time::instant();
        endpoint.serve(|line| Ok(line.to_owned())).unwrap();
        let elapsed = stilra_sys::time::instant().saturating_duration_since(started);

        // Must stop after the single turn budget (~250ms), not N * 250ms (750ms+).
        assert!(
            elapsed < Duration::from_millis(600),
            "serve blocked too long: {elapsed:?}"
        );
        drop(stalled);

        // Verify a healthy peer recovers and is served cleanly on the next turn.
        let mut healthy = UnixStream::connect(&sock).unwrap();
        healthy
            .set_read_timeout(Some(Duration::from_millis(250)))
            .unwrap();
        healthy.write_all(b"ping\n").unwrap();
        endpoint.serve(|line| Ok(line.to_owned())).unwrap();
        let mut reply = String::new();
        std::io::Read::read_to_string(&mut healthy, &mut reply).unwrap();
        assert_eq!(reply, "ok ping\n");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
