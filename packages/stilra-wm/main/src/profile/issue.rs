//! The compositor's side of the issue report: what only it knows (renderer, monitors, HDR),
//! the hotkey, and the `issue-report` / `issue-facts` control lines of `stilra report`.
use super::report::{self, Kind, Request};
use crate::State;
use std::{fmt::Write, io, os::fd::AsFd, path::PathBuf, time::SystemTime};
use stilra_sys::event::Poll;
use stilra_sys_dmabuf::pool::Background;

pub(crate) const TOKEN: u64 = (1 << 57) + 24;

struct Snapshot {
    home: PathBuf,
    logs: PathBuf,
    config: PathBuf,
    now: SystemTime,
    stamp: String,
    facts: String,
}

/// Bounded background worker for hotkey issue reports (`stilra report` CLI stays synchronous).
#[derive(Default)]
pub(crate) struct Worker {
    worker: Option<Background<io::Result<PathBuf>, Snapshot>>,
    in_flight: bool,
    done: Vec<io::Result<PathBuf>>,
}

impl Worker {
    #[cfg(feature = "testing")]
    pub(crate) fn in_flight(&self) -> bool {
        self.in_flight
    }

    fn submit(&mut self, poll: &Poll, snapshot: Snapshot) -> io::Result<()> {
        if self.worker.is_none() {
            let worker = Background::with_jobs("issue-report", run_snapshot)?;
            poll.watch(worker.as_fd(), TOKEN)?;
            self.worker = Some(worker);
        }

        self.in_flight = true;
        self.worker
            .as_ref()
            .expect("issue-report worker initialized")
            .submit(snapshot);

        Ok(())
    }
}

/// Renderer, monitors and white level; no window titles, app names or anything typed.
pub(crate) fn facts(state: &State) -> String {
    let mut out = String::new();

    let renderer = if state.render.gpu.is_some() {
        "vulkan"
    } else {
        "software"
    };
    let _ = writeln!(out, "renderer: {renderer}");
    let shm = state.render.gpu.as_ref().map_or_else(
        || "copy (software renderer)".into(),
        |gpu: &crate::gpu::Renderer| gpu.core.shm_import_report(),
    );
    let _ = writeln!(out, "shm import: {shm}");

    for output in &state.outputs {
        let (width, height) = output.native_size();
        let _ = writeln!(
            out,
            "monitor: {} {width}x{height} @ {:.3} Hz, scale {}",
            output.name,
            f64::from(output.refresh_mhz) / 1000.0,
            output.scale.factor()
        );
    }

    if let Some(color) = &state.render.output_color {
        let _ = writeln!(
            out,
            "hdr: reference white {} nits ({})",
            color.description.luminance.reference_white,
            color.white_source.as_str()
        );
    }

    out
}

fn stamp() -> String {
    let now = stilra_time::LocalTime::now();
    format!(
        "{:04}-{:02}-{:02}-{:02}.{:02}",
        now.date.year, now.date.month, now.date.day, now.hour, now.minute
    )
}

struct Paths {
    home: PathBuf,
    logs: PathBuf,
    config: PathBuf,
}

fn resolve_paths() -> io::Result<Paths> {
    let home = stilra_os::xdg::home().ok_or_else(|| io::Error::other("no HOME"))?;
    let logs = stilra_log::directory().ok_or_else(|| io::Error::other("no log directory"))?;
    let config = stilra_os::xdg::config_home().unwrap_or_else(|| home.join(".config"));

    Ok(Paths {
        home,
        logs,
        config: config.join("stilra"),
    })
}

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

fn format_result(result: io::Result<PathBuf>) -> String {
    match result {
        Ok(path) => format!("Report saved: {}", path.display()),
        Err(error) => format!("Report failed: {error}"),
    }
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

/// The report hotkey: snapshot compositor facts on the main thread, write the zip
/// on a background worker, and announce the result when the worker wakes the loop.
pub(crate) fn hotkey(state: &mut State) {
    if state.diagnostics.issue.in_flight {
        return;
    }

    let paths = match resolve_paths() {
        Ok(paths) => paths,
        Err(error) => {
            super::announce(state, "report", "Report", &format_result(Err(error)));
            return;
        }
    };

    let snapshot = Snapshot {
        home: paths.home,
        logs: paths.logs,
        config: paths.config,
        now: SystemTime::now(),
        stamp: stamp(),
        facts: facts(state),
    };

    if let Err(error) = state.diagnostics.issue.submit(&state.sync.poll, snapshot) {
        super::announce(state, "report", "Report", &format_result(Err(error)));
    }
}

/// Drains finished background issue-report writes and announces each outcome.
pub(crate) fn finish(state: &mut State) {
    let Some(worker) = &state.diagnostics.issue.worker else {
        return;
    };

    let mut done = std::mem::take(&mut state.diagnostics.issue.done);
    worker.finished(&mut done);

    if !done.is_empty() {
        state.diagnostics.issue.in_flight = false;
    }

    for result in done.drain(..) {
        let message = format_result(result);
        super::announce(state, "report", "Report", &message);
    }

    state.diagnostics.issue.done = done;
}

#[cfg(feature = "unit-tests")]
mod tests;
