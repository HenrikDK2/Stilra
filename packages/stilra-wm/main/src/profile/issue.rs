//! The half of the issue report that writes the archive: `wm-profile-glue` gathers what only
//! the compositor knows, `wm-session` packs it.
use crate::State;
use std::{io, path::PathBuf, time::SystemTime};
use wm_diagnostics_model::issue::Snapshot;
pub(crate) use wm_profile_glue::issue::{TOKEN, facts, finish};
use wm_profile_glue::issue::{resolve_paths, stamp};
use wm_session::report::{self, Kind, Request};
#[cfg(feature = "unit-tests")]
use {std::os::fd::AsFd, stilra_sys::event::Poll, wm_profile_glue::issue::format_result};

fn run_snapshot(snapshot: Snapshot) -> io::Result<PathBuf> {
    let saved = std::fs::read_to_string(snapshot.logs.join("hdr-report.txt")).unwrap_or_default();
    let live = format!("{}\nhdr report (last saved)\n{saved}", snapshot.facts);

    let result = report::write(&Request {
        kind: Kind::Manual,
        home: &snapshot.home,
        logs: &snapshot.logs,
        config: &snapshot.config,
        now: snapshot.now,
        stamp: &snapshot.stamp,
        live: &live,
        recording: None,
    });
    drop(live);
    drop(saved);
    drop(snapshot);
    stilra_sys::memory::release_unused_heap();

    result
}

/// Writes the report; `hdr` is the full HDR text where the caller has it, else the last
/// saved one is used.
pub(crate) fn write(state: &State, hdr: Option<String>) -> io::Result<PathBuf> {
    let paths = resolve_paths()?;
    let hdr = hdr.unwrap_or_else(|| {
        let saved = std::fs::read_to_string(paths.logs.join("hdr-report.txt")).unwrap_or_default();
        format!("hdr report (last saved)\n{saved}")
    });
    let live = format!("{}\n{hdr}", facts(state));

    let result = report::write(&Request {
        kind: Kind::Manual,
        home: &paths.home,
        logs: &paths.logs,
        config: &paths.config,
        now: SystemTime::now(),
        stamp: &stamp(),
        live: &live,
        recording: None,
    });
    drop(live);
    drop(hdr);
    drop(paths);
    stilra_sys::memory::release_unused_heap();

    result
}

/// The report hotkey, writing through `wm-session` on the worker.
pub(crate) fn hotkey(state: &mut State) {
    wm_profile_glue::issue::hotkey(state, run_snapshot);
}

#[cfg(feature = "unit-tests")]
mod tests;
