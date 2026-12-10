//! The compositor's side of the issue report: what only it knows (renderer, monitors, HDR),
//! the hotkey, and the `issue-report` / `issue-facts` control lines of `stilra report`.
use super::report::{self, Kind, Request};
use crate::State;
use std::{fmt::Write, io, path::PathBuf, time::SystemTime};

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

/// Writes the report; `hdr` is the full HDR text where the caller has it, else the last
/// saved one is used.
pub(crate) fn write(state: &State, hdr: Option<String>) -> io::Result<PathBuf> {
    let home = stilra_os::xdg::home().ok_or_else(|| io::Error::other("no HOME"))?;
    let logs = stilra_log::directory().ok_or_else(|| io::Error::other("no log directory"))?;
    let config = stilra_os::xdg::config_home().unwrap_or_else(|| home.join(".config"));
    let hdr = hdr.unwrap_or_else(|| {
        let saved = std::fs::read_to_string(logs.join("hdr-report.txt")).unwrap_or_default();
        format!("hdr report (last saved)\n{saved}")
    });
    let live = format!("{}\n{hdr}", facts(state));

    report::write(&Request {
        kind: Kind::Manual,
        home: &home,
        logs: &logs,
        config: &config.join("stilra"),
        now: SystemTime::now(),
        stamp: &stamp(),
        live: &live,
        recording: None,
    })
}

/// The report hotkey: write the zip, then say where it is.
pub(crate) fn hotkey(state: &mut State) {
    let message = match write(state, None) {
        Ok(path) => format!("Report saved: {}", path.display()),
        Err(error) => format!("Report failed: {error}"),
    };

    stilra_log::info!("report", "{message}");
    announce(state, &message);
}

fn announce(state: &mut State, message: &str) {
    if let Err(error) =
        state
            .programs
            .run_session(&["notify-send", "-t", "5000", "Stilra report", message])
    {
        stilra_log::warn!("report", "notify-send unavailable ({error}): {message}");
    }
}
