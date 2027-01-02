//! What only the compositor knows for `stilra report` (renderer, monitors, HDR), the report
//! hotkey and the announcement of its outcome. `wm/main` supplies the archive writer.
use std::{fmt::Write, io, path::PathBuf, time::SystemTime};
use wm_diagnostics_model::issue::Snapshot;
use wm_state::State;

pub const TOKEN: u64 = (1 << 57) + 24;

/// Renderer, monitors and white level; no window titles, app names or anything typed.
pub fn facts(state: &State) -> String {
    let mut out = String::new();

    let renderer = if state.render.gpu.is_some() {
        "vulkan"
    } else {
        "software"
    };

    writeln!(out, "renderer: {renderer}").expect("write to string");
    let shm = state.render.gpu.as_ref().map_or_else(
        || "copy (software renderer)".into(),
        |gpu: &wm_state::GpuRenderer| gpu.core.shm_import_report(),
    );
    writeln!(out, "shm import: {shm}").expect("write to string");

    for output in &state.outputs {
        let (width, height) = output.native_size();
        writeln!(
            out,
            "monitor: {} {width}x{height} @ {:.3} Hz, scale {}",
            output.name,
            f64::from(output.refresh_mhz) / 1000.0,
            output.scale.factor()
        )
        .expect("write to string");
    }

    if let Some(color) = &state.render.output_color {
        writeln!(
            out,
            "hdr: reference white {} nits ({})",
            color.description.luminance.reference_white,
            color.white_source.as_str()
        )
        .expect("write to string");
    }

    out
}

pub fn stamp() -> String {
    let now = stilra_time::LocalTime::now();
    format!(
        "{:04}-{:02}-{:02}-{:02}.{:02}",
        now.date.year, now.date.month, now.date.day, now.hour, now.minute
    )
}

pub struct Paths {
    pub home: PathBuf,
    pub logs: PathBuf,
    pub config: PathBuf,
}

pub fn resolve_paths() -> io::Result<Paths> {
    let home = stilra_os_api::xdg::home().ok_or_else(|| io::Error::other("no HOME"))?;
    let logs = stilra_log::directory().ok_or_else(|| io::Error::other("no log directory"))?;
    let config = stilra_os_api::xdg::config_home().unwrap_or_else(|| home.join(".config"));

    Ok(Paths {
        home,
        logs,
        config: config.join("stilra"),
    })
}

pub fn format_result(result: io::Result<PathBuf>) -> String {
    match result {
        Ok(path) => format!("Report saved: {}", path.display()),
        Err(error) => format!("Report failed: {error}"),
    }
}

/// The report hotkey: snapshot compositor facts on the main thread, write the zip
/// on a background worker, and announce the result when the worker wakes the loop.
pub fn hotkey(state: &mut State, run: fn(Snapshot) -> io::Result<PathBuf>) {
    if state.diagnostics.issue.in_flight() {
        return;
    }

    let paths = match resolve_paths() {
        Ok(paths) => paths,
        Err(error) => {
            crate::control::announce(state, "report", "Report", &format_result(Err(error)));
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

    let submitted = state
        .diagnostics
        .issue
        .submit(&state.sync.poll, TOKEN, run, snapshot);

    if let Err(error) = submitted {
        crate::control::announce(state, "report", "Report", &format_result(Err(error)));
    }
}

/// Drains finished background issue-report writes and announces each outcome.
pub fn finish(state: &mut State) {
    let Some(mut done) = state.diagnostics.issue.take_finished() else {
        return;
    };

    for result in done.drain(..) {
        let message = format_result(result);
        crate::control::announce(state, "report", "Report", &message);
    }

    state.diagnostics.issue.recycle(done);
}
