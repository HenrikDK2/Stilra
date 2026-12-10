//! Workspace pill, keyboard layout and switcher geometry repaints of `bench-panel`
//! (`--layout`, `--workspace`; port of measure_switches/measure_geometry).

use super::panel_io::{Panel, percentile};
use super::panel_steps::driver;
use crate::client::Pipes;
use crate::common::{Result, repo};
use crate::session::Session;
use std::fs;
use std::path::Path;

const FONT: &str = "libs/toolkit/font/tests/fixtures/NotoSans.ttf";
const STDERR: Pipes = Pipes {
    stdin: false,
    stdout: false,
    stderr: true,
};

fn env(size: &str) -> [(&str, &str); 2] {
    [("WM_PANEL_MEASURE", "1"), ("WM_BENCH_SIZE", size)]
}

fn report(size: &str, label: &str, costs: &mut [u64]) {
    costs.sort_unstable();
    println!(
        "{size}: {label} paint p50={:.2}us p99={:.2}us",
        percentile(costs, 0.50) as f64 / 1000.0,
        percentile(costs, 0.99) as f64 / 1000.0
    );
}

/// Measure workspace pill and keyboard layout label repaints.
pub fn switches(release: &Path, size: &str, smoke: bool, workspace: bool) -> Result<()> {
    let mut session = Session::start(
        release,
        &["--size", size],
        &env(size),
        Some("keyboard-layouts = us,de\n"),
    )?;
    // Layout timing needs no dock icons or service fixtures.
    let config = session.join("panel-config");
    fs::write(&config, "panel {\n dock =\n}\n").map_err(|e| e.to_string())?;
    let args = ["--config".to_owned(), config.display().to_string()];
    let proc = session.spawn(&release.join("panel"), &args, &[], STDERR)?;
    let mut panel = Panel { proc };
    panel.line("panel-frame-ready")?;
    let mut keys = driver(&mut session, "stream")?;
    let mut costs = Vec::new();

    for index in 0..if smoke { 2 } else { 30 } {
        let key = match (workspace, index % 2) {
            (false, _) => "Super+Shift+Space",
            (true, 0) => "Super+2",
            (true, _) => "Super+1",
        };

        keys.command(key)?;
        costs.push(panel.wait_redraw(if workspace { 2 } else { 1 }, None)?.0);
    }

    if !smoke {
        report(
            size,
            if workspace {
                "workspace switch"
            } else {
                "layout label"
            },
            &mut costs,
        );
    }

    Ok(())
}

/// Start a measured rail with deterministic fonts and fallback app badges.
fn geometry_panel(session: &mut Session, release: &Path) -> Result<Panel> {
    let font = repo::root().join(FONT).display().to_string();
    let config = session.join("geometry-panel");
    fs::write(
        &config,
        format!("panel {{\n font = {font}\n mono = {font}\n dock =\n}}\n"),
    )
    .map_err(|e| e.to_string())?;
    let home = session.path.display().to_string();
    let vars = [
        ("XDG_DATA_HOME".to_owned(), home.clone()),
        ("XDG_DATA_DIRS".to_owned(), home),
    ];
    let args = ["--config".to_owned(), config.display().to_string()];
    let proc = session.spawn(&release.join("panel"), &args, &vars, STDERR)?;
    let mut panel = Panel { proc };
    panel.line("full-redraw")?;
    panel.line("panel-frame-ready")?;

    Ok(panel)
}

fn geometry_step(session: &Session, panel: &mut Panel, key: &str, expected: usize) -> Result<u64> {
    session.send(&[key])?;
    let layout = panel.line("^(rail-layout|full-redraw) ")?;

    if !layout.starts_with("rail-layout ") {
        return Err(format!("expected rail-layout: {layout}"));
    }

    let moved = panel.line("^rail-reflow ")?;
    let distance: u64 = moved
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);

    if distance < 44 {
        return Err(format!("rail moved too little: {moved}"));
    }

    let redraw = panel.line("^(widget|full)-redraw ")?;
    let fields: Vec<&str> = redraw.split_whitespace().collect();

    if fields[..2] != ["widget-redraw", &expected.to_string()] {
        return Err(format!("unexpected redraw: {redraw}"));
    }

    panel.line("panel-frame-ready")?;
    let number = |text: Option<&str>| text.and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);

    Ok(number(layout.split_whitespace().nth(1)) + number(fields.get(2).copied()))
}

/// Measure switcher growth and shrinkage with two running app tiles.
pub fn geometry(release: &Path, size: &str, smoke: bool) -> Result<()> {
    let mut session = Session::start(release, &["--size", size], &env(size), None)?;
    let _alpha = session.client("57", &["--app-id", "geometry-alpha"])?;
    let _beta = session.client("65", &["--app-id", "geometry-beta"])?;
    let mut panel = geometry_panel(&mut session, release)?;
    let mut costs = Vec::new();

    for _ in 0..if smoke { 1 } else { 15 } {
        costs.push(geometry_step(&session, &mut panel, "Super+2", 4)?);
        costs.push(geometry_step(&session, &mut panel, "Super+1", 3)?);
    }

    if !smoke {
        report(size, "workspace geometry", &mut costs);
    }

    Ok(())
}
