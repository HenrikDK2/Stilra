//! The drawer and tooltip measurements of `bench-panel` (port of scripts/bench/bench-panel).

use super::panel_fixture::{CENTER_X, center};
use super::panel_io::{Driver, Panel, metric, percentile, schedstat};
use crate::client::Pipes;
use crate::common::Result;
use crate::session::Session;
use std::time::Instant;

/// How one scenario runs.
pub struct Mode<'a> {
    pub size: &'a str,
    pub smoke: bool,
    pub services: bool,
    pub suite: Option<usize>,
}

impl Mode<'_> {
    /// Samples of a drawer or tooltip measurement.
    pub fn count(&self) -> usize {
        self.suite.unwrap_or(if self.smoke { 2 } else { 30 })
    }
}

/// Two latency series and the CPU the panel spent while taking them.
pub struct Timing {
    pub first: Vec<u64>,
    pub second: Vec<u64>,
    pub cpu: u64,
}

pub const PIPES: Pipes = Pipes {
    stdin: true,
    stdout: true,
    stderr: false,
};

fn micros(value: u64) -> f64 {
    value as f64 / 1000.0
}

/// Send input and block until the resulting full repaint is committed.
///
/// Returns the input-to-commit latency and the panel's paint time in ns.
fn drawer_step(panel: &mut Panel, input: &mut Driver, command: &str) -> Result<(u64, u64)> {
    let start = Instant::now();
    input.command(command)?;
    let painted = panel.line("full-redraw ")?;
    let latency = start.elapsed().as_nanos() as u64;
    panel.line("panel-frame-ready")?;
    let paint = painted
        .split_whitespace()
        .nth(2)
        .and_then(|field| field.parse().ok())
        .ok_or_else(|| format!("bad full-redraw {painted:?}"))?;

    Ok((latency, paint))
}

/// Start a `wm-bench` stream or pointer driver and wait for it.
pub fn driver(session: &mut Session, kind: &str) -> Result<Driver> {
    let mut proc = session.bench_tool(&[kind], PIPES)?;
    proc.wait_stdout("ready")?;

    Ok(Driver { proc })
}

/// Move the pointer to `x`,`y` and wait for the move to be delivered.
pub fn move_to(pointer: &mut Driver, x: usize, y: usize) -> Result<()> {
    pointer.run(&format!("move {x} {y}"))
}

/// Hover redraw: move the pointer and wait for the widget commit.
pub fn redraw(panel: &mut Panel, pointer: &mut Driver, x: usize) -> Result<(u64, u64)> {
    move_to(pointer, x, 62)?;

    panel.wait_redraw(1, None)
}

fn slider_focus(panel: &mut Panel, keys: &mut Driver, mode: &Mode) -> Result<()> {
    drawer_step(panel, keys, "Super+s")?;
    keys.command("Tab")?;
    panel.wait_redraw(1, None)?;
    let mut costs = Vec::new();

    for index in 0..if mode.smoke { 2 } else { 100 } {
        keys.command(if index % 2 == 0 { "Tab" } else { "Shift+Tab" })?;
        costs.push(panel.wait_redraw(2, None)?.0);
    }

    drawer_step(panel, keys, "Escape")?;
    costs.sort_unstable();
    println!(
        "{}: slider focus paint p50={:.2}us p99={:.2}us",
        mode.size,
        micros(percentile(&costs, 0.50)),
        micros(percentile(&costs, 0.99))
    );

    Ok(())
}

/// Open and close the dashboard: latency, paint time and CPU per open.
pub fn drawer(
    session: &mut Session,
    panel: &mut Panel,
    pointer: &mut Driver,
    mode: &Mode,
) -> Result<Timing> {
    let mut keys = driver(session, "stream")?;

    if mode.services && mode.suite.is_none() {
        slider_focus(panel, &mut keys, mode)?;
    }

    move_to(pointer, 500, 100)?;
    let (mut opens, mut closes, mut paints) = (Vec::new(), Vec::new(), Vec::new());
    let before = schedstat(panel.pid())?.0;

    for _ in 0..mode.count() {
        let (latency, paint) = drawer_step(panel, &mut keys, "Super+s")?;
        opens.push(latency);
        paints.push(paint);
        closes.push(drawer_step(panel, pointer, "button left down")?.0);
        pointer.reply()?;
        pointer.run("button left up")?;
    }

    let cpu = schedstat(panel.pid())?.0 - before;

    if mode.suite.is_none() && !mode.smoke {
        report_drawer(
            panel.pid(),
            mode.size,
            (&mut opens, &mut closes, &mut paints),
            cpu,
        )?;
    }

    Ok(Timing {
        first: opens,
        second: closes,
        cpu,
    })
}

fn report_drawer(
    pid: u32,
    size: &str,
    series: (&mut [u64], &mut [u64], &mut [u64]),
    cpu: u64,
) -> Result<()> {
    let (opens, closes, paints) = series;
    opens.sort_unstable();
    closes.sort_unstable();
    paints.sort_unstable();
    println!(
        "{size}: drawer open key-to-commit min={:.0}us p50={:.0}us p99={:.0}us \
         paint min={:.0}us p50={:.0}us cpu={:.0}us/open+close pss={}KiB",
        micros(opens[0]),
        micros(percentile(opens, 0.50)),
        micros(percentile(opens, 0.99)),
        micros(paints[0]),
        micros(percentile(paints, 0.50)),
        cpu as f64 / opens.len() as f64 / 1000.0,
        metric(pid, "Pss", "smaps_rollup")?
    );
    println!(
        "{size}: drawer dismiss click-to-commit min={:.0}us p50={:.0}us p99={:.0}us",
        micros(closes[0]),
        micros(percentile(closes, 0.50)),
        micros(percentile(closes, 0.99))
    );

    Ok(())
}

/// Hover two dock tiles alternately and measure their tooltip commits.
pub fn popup(panel: &mut Panel, pointer: &mut Driver, mode: &Mode) -> Result<Timing> {
    let before = schedstat(panel.pid())?.0;
    let (mut opens, mut closes, mut paints) = (Vec::new(), Vec::new(), Vec::new());

    for index in 0..mode.count() {
        move_to(pointer, 500, 100)?;
        let start = Instant::now();
        move_to(pointer, CENTER_X, center(index % 2))?;
        let painted = panel.line("popup-paint ")?;
        opens.push(start.elapsed().as_nanos() as u64);
        paints.push(
            painted
                .split_whitespace()
                .nth(1)
                .and_then(|field| field.parse::<u64>().ok())
                .ok_or_else(|| format!("bad popup-paint {painted:?}"))?,
        );
        panel.line("popup-frame-ready")?;

        if mode.suite.is_some() {
            let start = Instant::now();
            redraw(panel, pointer, 500)?;
            closes.push(start.elapsed().as_nanos() as u64);
        }
    }

    let cpu = schedstat(panel.pid())?.0 - before;

    if mode.suite.is_none() && !mode.smoke {
        opens.sort_unstable();
        paints.sort_unstable();
        println!(
            "{}: tooltip hover move-to-commit min={:.0}us p50={:.0}us paint min={:.0}us \
             cpu={:.0}us/popup",
            mode.size,
            micros(opens[0]),
            micros(percentile(&opens, 0.50)),
            micros(paints[0]),
            cpu as f64 / opens.len() as f64 / 1000.0
        );
    }

    Ok(Timing {
        first: opens,
        second: closes,
        cpu,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_counts_follow_the_mode() {
        let mut mode = Mode {
            size: "1920x1080",
            smoke: false,
            services: false,
            suite: None,
        };

        assert_eq!(mode.count(), 30);
        mode.smoke = true;
        assert_eq!(mode.count(), 2);
        mode.suite = Some(7);
        assert_eq!(mode.count(), 7);
    }
}
