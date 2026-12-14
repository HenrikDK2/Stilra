//! The bounded Bubblewrap info frame and its validated init process identity.

use super::{children, namespace_of};
use crate::minijson::{self, Json};
use std::io::{self, Read};
use std::os::fd::AsFd;
use stilra_sys::{event::Poll, peercred::PeerProcess};

// Bubblewrap 0.9/0.13 emit child-pid and at most six namespace IDs: under 512 bytes,
// even with a ten-digit PID and twenty-digit namespace IDs. Reject unexpected growth.
const INFO_LIMIT: u64 = 512;

pub(super) fn read_pid(reader: impl Read) -> io::Result<u32> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid bwrap init information");
    let mut text = String::new();
    reader.take(INFO_LIMIT + 1).read_to_string(&mut text)?;

    if text.len() as u64 > INFO_LIMIT {
        return Err(invalid());
    }

    let Some(Json::Obj(fields)) = minijson::parse(&text) else {
        return Err(invalid());
    };
    let mut pids = fields.iter().filter(|(name, _)| name == "child-pid");
    let Some((_, Json::Num(_))) = pids.next() else {
        return Err(invalid());
    };

    if pids.next().is_some() {
        return Err(invalid());
    }

    // minijson stores f64 numbers. Parse this protocol's decimal token exactly so a
    // fractional value cannot round into an accepted PID, and reject non-JSON +/zero prefixes.
    let mut key = text.split("\"child-pid\"");
    let value = key.nth(1).ok_or_else(invalid)?;
    if key.next().is_some() {
        return Err(invalid());
    }
    let value = value.trim_start().strip_prefix(':').ok_or_else(invalid)?;
    let token = value.split([',', '}']).next().ok_or_else(invalid)?.trim();
    if token.starts_with('0') || !token.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid());
    }
    let pid = token.parse::<i32>().map_err(|_| invalid())?;
    (pid > 0).then_some(pid as u32).ok_or_else(invalid)
}

pub(super) fn identity(parent: u32, pid: u32) -> io::Result<(PeerProcess, Poll, u64)> {
    // Acquire before inspecting procfs; subsequent signals cannot follow PID reuse.
    let init = PeerProcess::from_pid(pid)?;
    let namespace = namespace_of(pid).ok_or_else(|| io::Error::other("no init pid namespace"))?;
    let harness = namespace_of(std::process::id())
        .ok_or_else(|| io::Error::other("no harness pid namespace"))?;

    if namespace == harness {
        return Err(io::Error::other("sandbox shares the harness pid namespace"));
    }

    if !children(parent).contains(&pid) {
        return Err(io::Error::other("sandbox init is no longer bwrap's child"));
    }

    let exited = Poll::new()?;
    exited.watch(init.as_fd(), 0)?;

    if !init.is_alive() {
        return Err(io::Error::other("sandbox init ended during startup"));
    }

    Ok((init, exited, namespace))
}
