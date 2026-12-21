//! Drive the WM-launched panel. The measurement stream carries no application names or keys.

mod launch;
use super::{Input, Phase, Result, Session, measure};
use crate::clock::clock_ns;
use crate::common::json::Json;
pub(super) use launch::pace;
use std::collections::VecDeque;
use std::io::BufRead;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

type Point = (i32, i32);

#[derive(Clone, Copy, Default)]
struct Rail {
    workspace: usize,
    dashboard: bool,
    tile: i32,
    centers: [Point; 2],
    windows: usize,
}

enum Frame {
    Mapped(u32, super::Kind),
    Rail(Rail),
    Preview(i32, bool),
    Workspace(usize),
}

fn frame(line: &str) -> Option<Frame> {
    let mut fields = line.split_whitespace();
    match fields.next()? {
        "rail-frame" => Some(Frame::Rail(Rail {
            workspace: fields.next()?.parse().ok()?,
            dashboard: fields.next()?.parse().ok()?,
            tile: fields.next()?.parse().ok()?,
            centers: [
                (fields.next()?.parse().ok()?, fields.next()?.parse().ok()?),
                (fields.next()?.parse().ok()?, fields.next()?.parse().ok()?),
            ],
            windows: fields.next()?.parse().ok()?,
        })),
        "active-workspace" => Some(Frame::Workspace(fields.next()?.parse().ok()?)),
        "preview-frame" => Some(Frame::Preview(
            fields.next()?.parse().ok()?,
            fields.next()?.parse().ok()?,
        )),
        _ => None,
    }
}

/// The newest compositor and panel log lines, which explain a frame that never came.
#[derive(Clone, Default)]
struct Tail(Arc<Mutex<VecDeque<String>>>);

impl Tail {
    const LINES: usize = 12;

    fn push(&self, line: String) {
        let mut lines = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if lines.len() == Self::LINES {
            lines.pop_front();
        }
        lines.push_back(line);
    }

    /// `error` with the kept lines below it.
    fn explain(&self, error: String) -> String {
        let lines = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        lines
            .iter()
            .fold(error + "\nlast log lines:", |text, line| {
                text + "\n  " + line
            })
    }
}

pub(super) struct Panel {
    stream: Receiver<Frame>,
    rail: Rail,
    log: Tail,
}

impl Panel {
    pub fn start(session: &mut Session) -> Result<Self> {
        let log = session.wm_stderr.take().ok_or("missing compositor log")?;
        let (sender, stream) = mpsc::channel();
        let wm = session.wm_pid;
        let tail = Tail::default();
        let kept = tail.clone();
        std::thread::spawn(move || {
            let mut maps = launch::Maps::default();
            for line in log.lines().map_while(std::result::Result::ok) {
                if let Some(frame) = frame(&line).or_else(|| maps.observe(wm, &line)) {
                    let _ = sender.send(frame);
                } else {
                    kept.push(line);
                }
            }
        });
        let mut panel = Self {
            stream,
            rail: Rail::default(),
            log: tail,
        };
        panel
            .wait("initial panel frame", |f| matches!(f, Frame::Rail(_)))
            .map_err(|error| {
                format!("{error}\nThe panel reports frames only when built with stilra-sys/test-switches.")
            })?;
        Ok(panel)
    }

    fn wait(&mut self, what: &str, ready: impl Fn(&Frame) -> bool) -> Result<Frame> {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let frame = self
                .stream
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|error| {
                    self.log.explain(format!(
                        "{what} not observed on workspace {}: {error}",
                        self.rail.workspace
                    ))
                })?;
            if let Frame::Rail(rail) = frame {
                self.rail = rail;
            }
            if ready(&frame) {
                return Ok(frame);
            }
        }
    }

    fn refresh(&mut self) {
        for frame in self.stream.try_iter() {
            if let Frame::Rail(rail) = frame {
                self.rail = rail;
            }
        }
    }

    /// One count per foreign toplevel, including multiple windows on a single tile.
    /// Keep a bounded grace period for slow real applications. A shortfall must
    /// remain visible even if the existing filler placement checks all passed.
    pub fn wait_for_windows(&mut self, expected: usize) -> usize {
        self.refresh();
        let deadline = Instant::now() + Duration::from_secs(4);
        while self.rail.windows < expected && Instant::now() < deadline {
            match self
                .stream
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(Frame::Rail(rail)) => self.rail = rail,
                Ok(_) => {}
                Err(_) => break,
            }
        }
        expected.saturating_sub(self.rail.windows)
    }

    pub fn exercise(
        &mut self,
        pid: u32,
        input: &mut Input,
        phases: &mut Vec<Phase>,
        rounds: usize,
        workspaces: usize,
    ) -> Result<()> {
        self.refresh();
        if self.rail.workspace != 1 {
            self.wait(
                "return to workspace 1",
                |f| matches!(f, Frame::Rail(r) if r.workspace == 1),
            )?;
        }
        let pair = self.rail.centers;
        if pair[1] != (0, 0) {
            phases.push(self.burst(pid, input, rounds)?);
        }
        if workspaces > 1 {
            phases.push(measure("Super+W", pid, input, |input| {
                self.overview(input, workspaces)
            })?);
        }
        phases.push(measure("Dashboard", pid, input, |input| {
            input.tap("Super+S", 0)?;
            self.wait(
                "Dashboard open",
                |f| matches!(f, Frame::Rail(r) if r.dashboard),
            )?;
            std::thread::sleep(Duration::from_millis(250));
            input.tap("Escape", 0)?;
            self.wait(
                "Dashboard dismissal",
                |f| matches!(f, Frame::Rail(r) if !r.dashboard),
            )?;
            Ok(())
        })?);
        // A cold client can miss its intended workspace or start after the
        // keyboard trials. Use the freshly painted desktop if we lacked a pair.
        self.refresh();
        if pair[1] == (0, 0) && self.rail.centers[1] != (0, 0) {
            phases.push(self.burst(pid, input, rounds)?);
        }
        if self.rail.tile != 0 {
            phases.push(measure("app preview", pid, input, |input| {
                self.preview(input)
            })?);
        }
        // Hold a static screen so the report can read idle wakeups and CPU.
        phases.push(measure("idle", pid, input, |_| {
            std::thread::sleep(IDLE_HOLD);
            Ok(())
        })?);
        Ok(())
    }

    fn burst(&self, pid: u32, input: &mut Input, rounds: usize) -> Result<Phase> {
        // wm_panel_v1.window coordinates are normalized to 65535 on each axis.
        let [a, b] = self
            .rail
            .centers
            .map(|(x, y)| (x * input.size.0 / 65535, y * input.size.1 / 65535));
        println!(
            "Cursor targets {a:?} and {b:?} on workspace {}",
            self.rail.workspace
        );
        input.motion(a.0, a.1)?;
        measure("cursor A/B", pid, input, |input| {
            for _ in 0..rounds {
                for (x, y) in [b, a].into_iter().cycle().take(24) {
                    let stamp = input.motion(x, y)?;
                    // Bound attribution by this exact reply. Queueing in the
                    // injector before send belongs outside the interval.
                    let reply = clock_ns()? as u64;
                    input.sent.push(stamp);
                    input.lags.push(reply.saturating_sub(stamp) as f64 / 1e6);
                    std::thread::sleep(Duration::from_millis(12));
                }
            }
            Ok(())
        })
    }

    fn overview(&mut self, input: &mut Input, workspaces: usize) -> Result<()> {
        // Use the injector's single connection for held keys. A stream combo clears
        // its modifiers immediately, closing the overview before the next cycle.
        self.refresh();
        let origin = self.rail.workspace;
        let mut path = vec![origin];
        input.command("key 125 down")?; // KEY_LEFTMETA
        // Stop on a different desktop. A second W with only two would wrap.
        for _ in 0..(workspaces - 1).min(2) {
            let previous = *path.last().unwrap_or(&origin);
            input.command("key 17 down")?; // KEY_W
            input.command("key 17 up")?;
            // The overview can cover the rail and defer its frame callbacks.
            let Frame::Workspace(selected) = self.wait(
                "Super+W workspace change",
                |f| matches!(f, Frame::Workspace(next) if *next != previous),
            )?
            else {
                return Err("missing overview selection".into());
            };
            path.push(selected);
            std::thread::sleep(Duration::from_millis(180));
        }
        input.command("key 125 up")?;
        std::thread::sleep(Duration::from_millis(250));
        self.refresh();
        if path.last() != Some(&self.rail.workspace) {
            self.wait(
                "selected workspace on the rail",
                |f| matches!(f, Frame::Rail(r) if path.last() == Some(&r.workspace)),
            )?;
        }
        if self.rail.workspace == origin {
            return Err(format!(
                "Super+W selection {path:?} did not persist after release"
            ));
        }
        println!("Super+W workspace sequence {path:?}");
        Ok(())
    }

    fn preview(&mut self, input: &mut Input) -> Result<()> {
        input.point(36, self.rail.tile)?;
        let Frame::Preview(top, _) =
            self.wait("dock preview popup", |f| matches!(f, Frame::Preview(..)))?
        else {
            return Err("missing popup position".into());
        };
        // Interior of the first image in both compact and full-size grids.
        input.point(166, top + 90)?;
        self.wait("hovered live preview", |f| {
            matches!(f, Frame::Preview(_, true))
        })?;
        input.command("scroll down")?;
        input.point(input.size.0 * 3 / 4, input.size.1 / 2)?;
        std::thread::sleep(Duration::from_millis(350));
        Ok(())
    }
}

/// Static-screen phase length: well past the report's two-second idle gap.
const IDLE_HOLD: Duration = Duration::from_secs(8);

pub(super) fn summary(rows: &mut Vec<String>, phases: &[Phase], events: &[Json]) {
    if let Some(dashboard) = phases.iter().find(|p| p.name == "Dashboard") {
        rows.push(
            "\nInteractive run with panel and animations enabled. Compare only with matching runs."
                .into(),
        );
        let restored = super::evidence::focus_restored(&dashboard.window, events);
        rows.push(format!(
            "Dashboard opened and dismissed. Focus restoration: {restored}."
        ));
        rows.push(if phases.iter().any(|p| p.name == "Super+W") {
            "Super+W cycled occupied workspaces and released Super.".into()
        } else {
            "Super+W skipped (fewer than two workspaces requested or populated).".into()
        });
        rows.push(if phases.iter().any(|p| p.name == "app preview") {
            "Dock preview opened and a live image was hovered.".into()
        } else {
            "Dock preview skipped (no visible running tile).".into()
        });
    }
}

#[cfg(test)]
mod tests;
