//! Which running application a stream or sound client belongs to.
//!
//! The process decides where it can: every Electron app calls its sound "Chromium", and a game
//! under Wine or a Java program is only known by the process that owns its window. Sandboxed
//! apps report a process number of their own namespace, so a number counts only when that
//! process runs the program the app names. The names the app gives follow.

use stilra_pulse::Identity;

/// Browser, helper and audio processes sit at most this far below the window's process.
const MAX_ANCESTORS: usize = 16;

/// One application with a window, a tray item or a media player.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Running {
    /// Stable identity: the desktop file ID, else the window's application ID.
    pub key: String,
    pub label: String,
    /// What the app may call itself: IDs, window class, program and display name.
    pub names: Vec<String>,
    /// Processes that own its windows.
    pub pids: Vec<u32>,
    /// Its desktop entry or media player says that it can make sound.
    pub plays: bool,
    /// A terminal: programs started inside are not part of it.
    pub hosts: bool,
}

/// The process table, replaceable for tests.
pub(super) trait Processes {
    fn parent(&self, pid: u32) -> Option<u32>;
    /// File name of the program the process runs; `None` when it cannot be read.
    fn program(&self, pid: u32) -> Option<String>;
}

/// `/proc` of this session.
pub(super) struct Proc;

impl Processes for Proc {
    fn parent(&self, pid: u32) -> Option<u32> {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
        let parent = status.lines().find_map(|line| line.strip_prefix("PPid:"))?;

        parent.trim().parse().ok().filter(|parent| *parent > 1)
    }

    fn program(&self, pid: u32) -> Option<String> {
        let path = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;

        Some(path.file_name()?.to_str()?.to_owned())
    }
}

/// Index in `running` of the application that `app` belongs to.
pub(super) fn owner(
    app: &Identity,
    running: &[Running],
    processes: &impl Processes,
) -> Option<usize> {
    by_process(app, running, processes).or_else(|| by_name(app, running))
}

fn by_process(app: &Identity, running: &[Running], processes: &impl Processes) -> Option<usize> {
    let mut pid = app.pid?;

    if let (Some(claimed), Some(real)) = (&app.binary, processes.program(pid))
        && program(claimed) != program(&real)
    {
        return None;
    }

    for distance in 0..MAX_ANCESTORS {
        // perf-ok: an app owns a few windows, and few apps run
        let found = running.iter().position(|entry| entry.pids.contains(&pid));

        if let Some(index) = found {
            return (distance == 0 || !running[index].hosts).then_some(index);
        }

        pid = processes.parent(pid)?;
    }

    None
}

fn by_name(app: &Identity, running: &[Running]) -> Option<usize> {
    let name = app.name.as_deref().filter(|_| !borrowed_name(app));

    [&app.id, &app.binary, &app.icon]
        .into_iter()
        .filter_map(|name| name.as_deref())
        .chain(name)
        .map(program)
        .find_map(|name| running.iter().position(|entry| entry.answers_to(&name)))
}

/// An app built on Electron plays as "Chromium" without being that browser.
pub(super) fn borrowed_name(app: &Identity) -> bool {
    app.name.as_deref() == Some("Chromium")
        && app
            .binary
            .as_deref()
            .is_some_and(|binary| !program(binary).contains("chrom"))
}

/// A program name without the marks package tools add around the real one.
pub(super) fn program(name: &str) -> String {
    let name = name.strip_prefix('.').unwrap_or(name);
    let name = name.strip_suffix("-wrapped").unwrap_or(name);
    let name = name.strip_suffix(".exe").unwrap_or(name);

    name.to_lowercase()
}

impl Running {
    fn answers_to(&self, name: &str) -> bool {
        self.names.iter().any(|known| {
            let known = program(known);
            known == name || known.rsplit('.').next() == Some(name)
        })
    }
}

#[cfg(test)]
pub(super) mod tests;
