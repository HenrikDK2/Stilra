//! The hover, drawer and tooltip scenario of `bench-panel` once the rail is up.

use super::panel::idle_switches;
use super::panel_io::{Panel, metric, percentile, schedstat};
use super::panel_steps::{self as steps, Mode, Timing};
use crate::common::Result;
use crate::common::json::Json;
use crate::session::Session;
use std::time::Duration;

/// What the first frames and the icon queue cost, in ns.
pub struct Startup {
    pub cold: u64,
    pub startup: u64,
    pub stall: u64,
    pub total: u64,
}

fn series(values: &[u64]) -> Json {
    Json::Arr(values.iter().map(|&v| Json::Num(v as f64)).collect())
}

/// The result object of `--suite`.
fn suite_json(
    mode: &Mode,
    panel: &Panel,
    hover: (&[u64], u64),
    timings: (&Timing, &Timing),
) -> Result<Json> {
    let (drawer, popup) = timings;
    let num = |value: u64| Json::Num(value as f64);
    let pid = panel.pid();
    let fields = vec![
        ("size", Json::Str(mode.size.to_owned())),
        ("redraw", series(hover.0)),
        ("cpu", num(hover.1)),
        ("drawer_open", series(&drawer.first)),
        ("drawer_close", series(&drawer.second)),
        ("drawer_cpu", num(drawer.cpu)),
        ("popup", series(&popup.first)),
        ("popup_close", series(&popup.second)),
        ("popup_cpu", num(popup.cpu)),
        ("wakeups", num(idle_switches(pid)?)),
        ("pss", num(metric(pid, "Pss", "smaps_rollup")?)),
        ("rss", num(metric(pid, "Rss", "smaps_rollup")?)),
    ];
    let object = Json::Obj(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect());
    Ok(object)
}

/// Idle wakeups over ten seconds.
fn idle_wakes(pid: u32) -> Result<u64> {
    let before = schedstat(pid)?.1;
    std::thread::sleep(Duration::from_secs(10));

    Ok(schedstat(pid)?.1 - before)
}

/// Hover redraws, then the drawer and tooltip measurements.
pub fn scenario(
    session: &mut Session,
    panel: &mut Panel,
    mode: &Mode,
    started: &Startup,
) -> Result<Option<Json>> {
    let mut pointer = steps::driver(session, "pointer")?;
    let mut samples = Vec::new();
    let mut backing = 0;
    let before = schedstat(panel.pid())?.0;
    let count = mode.suite.unwrap_or(if mode.smoke { 2 } else { 100 });

    for index in 0..count {
        let (cost, bytes) =
            steps::redraw(panel, &mut pointer, if index % 2 == 0 { 24 } else { 96 })?;
        samples.push(cost);
        backing = bytes;
    }

    let cpu = schedstat(panel.pid())?.0 - before;

    if mode.suite.is_some() {
        let drawer = steps::drawer(session, panel, &mut pointer, mode)?;
        let popup = steps::popup(panel, &mut pointer, mode)?;

        return suite_json(mode, panel, (&samples, cpu), (&drawer, &popup)).map(Some);
    }

    if !mode.smoke {
        report(
            mode.size,
            panel.pid(),
            &mut samples,
            cpu,
            (started, backing),
        )?;
    }

    steps::drawer(session, panel, &mut pointer, mode)?;
    steps::popup(panel, &mut pointer, mode)?;

    Ok(None)
}

fn report(
    size: &str,
    pid: u32,
    samples: &mut [u64],
    cpu: u64,
    facts: (&Startup, u64),
) -> Result<()> {
    let (started, backing) = facts;
    samples.sort_unstable();
    let wakes = idle_wakes(pid)?;
    println!(
        "{size}: startup={:.3}ms cold_startup={:.3}ms p50={:.2}us p99={:.2}us \
         cpu={:.2}us/event pss={}KiB peak_rss={}KiB pixel_buffers={backing}B \
         idle_wakes={}/10s icon_stall={:.2}ms icon_total={:.2}ms",
        started.startup as f64 / 1e6,
        started.cold as f64 / 1e6,
        percentile(samples, 0.50) as f64 / 1000.0,
        percentile(samples, 0.99) as f64 / 1000.0,
        cpu as f64 / samples.len() as f64 / 1000.0,
        metric(pid, "Pss", "smaps_rollup")?,
        metric(pid, "VmHWM", "status")?,
        wakes,
        started.stall as f64 / 1e6,
        started.total as f64 / 1e6,
    );

    if wakes != 0 {
        return Err(format!("{size}: panel woke {wakes} times while idle"));
    }

    Ok(())
}
