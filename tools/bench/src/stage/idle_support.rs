//! Helpers of the idle desktop fixture: child start-up, process lookup and the bus config.

use super::Ctx;
use super::launch::Io;
use super::lines::Kid;
use super::session::Session;
use crate::common::Result;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

pub const BUS_CONFIG: &str = concat!(
    "<!DOCTYPE busconfig PUBLIC \"-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN\"\n",
    " \"http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd\">\n",
    "<busconfig>\n",
    "  <type>session</type>\n",
    "  <listen>unix:path={root}/bus</listen>\n",
    "  <servicedir>{root}/services</servicedir>\n",
    "  <policy context=\"default\">\n",
    "    <allow send_destination=\"*\" eavesdrop=\"true\"/>\n",
    "    <allow eavesdrop=\"true\"/>\n",
    "    <allow own=\"*\"/>\n",
    "  </policy>\n",
    "</busconfig>\n",
);

pub fn sibling(ctx: &Ctx, name: &str) -> PathBuf {
    ctx.exe.with_file_name(name)
}

/// Start a child, keep its pipes open for the whole run, return its pid.
pub fn launch(
    session: &mut Session,
    keep: &mut Vec<Kid>,
    program: &Path,
    args: &[impl AsRef<std::ffi::OsStr>],
    env: &[(String, String)],
    io: [Io; 3],
) -> Result<u32> {
    let kid = session.spawn(program, args, env, io)?;
    let pid = kid.pid();
    keep.push(kid);

    Ok(pid)
}

pub fn last(keep: &[Kid]) -> Result<&Kid> {
    keep.last().ok_or_else(|| "no child started".to_owned())
}

pub fn quiet() -> [Io; 3] {
    [Io::Null, Io::Log, Io::Log]
}

/// Direct and transitive children of `pid`.
pub fn descendants(pid: u32) -> Vec<u32> {
    let mut found = Vec::new();
    let tasks = fs::read_dir(format!("/proc/{pid}/task"))
        .into_iter()
        .flatten()
        .flatten();

    for task in tasks {
        let children = fs::read_to_string(task.path().join("children")).unwrap_or_default();

        for child in children
            .split_whitespace()
            .filter_map(|c| c.parse::<u32>().ok())
        {
            found.push(child);
            found.extend(descendants(child));
        }
    }

    found
}

/// Process of command name `comm` below `parent`.
pub fn process_id(parent: u32, comm: &str) -> Result<u32> {
    descendants(parent)
        .into_iter()
        .find(|pid| {
            let name = fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();

            name.trim() == comm
        })
        .ok_or_else(|| format!("{comm} is not running under pid {parent}"))
}

pub fn wait_for(path: &Path, timeout: Duration, what: &str) -> Result<()> {
    let end = Instant::now() + timeout;

    while !path.exists() {
        if Instant::now() > end {
            return Err(format!("timed out waiting for {what}"));
        }

        sleep(Duration::from_millis(1));
    }

    Ok(())
}
