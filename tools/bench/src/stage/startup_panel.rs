//! Panel popup and lock screen launches of the startup benchmark.

use super::Ctx;
use super::launch::{Io, Opts};
use super::panel_fixture::{CENTER_X, DOCK, center, fixture};
use super::pointer::PointerClient;
use super::session::Session;
use super::startup_app::env_value;
use super::startup_log::Deadline;
use super::trace::clock_ns;
use crate::common::Result;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

const PANEL_DEADLINE: Duration = Duration::from_secs(10);

/// From the key press or pointer move to the panel popup's marker line.
pub fn panel_sample(ctx: &mut Ctx, key: Option<&str>, marker: &str) -> Result<Vec<f64>> {
    let mut session = Session::start(ctx, Opts::new(0))?;
    let deadline = Deadline::new(PANEL_DEADLINE, "panel popup startup");
    let data = PathBuf::from(env_value(&session, "XDG_DATA_HOME")?);
    fixture(&data)?;
    let config = session.path.join("panel-config");
    fs::write(
        &config,
        format!("panel {{\n    dock = {}\n}}\n", DOCK.join(" ")),
    )
    .map_err(|e| e.to_string())?;
    let env = [
        ("WM_PANEL_MEASURE".to_owned(), "1".to_owned()),
        ("XDG_DATA_DIRS".to_owned(), data.display().to_string()),
    ];
    let program = session.bench.with_file_name("panel");
    let args = ["--config".to_owned(), config.display().to_string()];
    let panel = session.spawn(&program, &args, &env, [Io::Null, Io::Log, Io::Pipe])?;
    let lines = panel.err.as_ref().ok_or("panel stderr")?;
    lines.receive(Some("panel-frame-ready"), PANEL_DEADLINE, true, &panel.name)?;

    let start = match key {
        Some(key) => session.send(key)?,
        None => {
            let mut pointer = PointerClient::start(&mut session, ctx.timeout)?;

            pointer.command(&format!("move {CENTER_X} {}", center(1)))?
        }
    };

    lines.receive(Some(marker), PANEL_DEADLINE, true, &panel.name)?;
    deadline.check()?;

    Ok(vec![(clock_ns()? - start) as f64])
}

pub fn lock_sample(ctx: &mut Ctx) -> Result<Vec<f64>> {
    let mut session = Session::start(ctx, Opts::new(0))?;
    let start = clock_ns()?;
    let program = session.bench.with_file_name("lock");
    let no_args: [&str; 0] = [];
    let screen = session.spawn(&program, &no_args, &[], [Io::Null, Io::Pipe, Io::Log])?;
    screen.receive(Some("drawn"), PANEL_DEADLINE)?;

    Ok(vec![(clock_ns()? - start) as f64])
}
