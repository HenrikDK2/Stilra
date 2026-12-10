//! Bench surfaces and the pointer client of a session (surface/grab helpers of bench_drag.py).

use super::launch::Io;
use super::lines::Kid;
use super::pyrandom::PyRandom;
use super::session::Session;
use crate::common::Result;
use std::time::Duration;

/// Gap between injected motions: one 120 Hz frame period.
pub const MOTION_PERIOD: Duration = Duration::from_nanos(1_000_000_000 / 120);
const SWEEP_SEED: u32 = 17;
const SWEEP_RANGE_DIVISOR: i64 = 5;
const MAX_STEP_PIXELS: i64 = 12;
const RETRACE_PERIOD: usize = 19;
const RETRACE_STEPS: [usize; 2] = [9, 12];
/// Scenarios where a tiled window sits under the dragged floating one.
const LAYERED: [&str; 3] = ["drag-over-tile", "drag-tile-preview", "resize-visible-edge"];

/// Options of a bench surface client.
#[derive(Default, Clone, Copy)]
pub struct Surface<'a> {
    pub animate: bool,
    pub progress: bool,
    pub content: Option<&'a str>,
    pub damage: Option<&'a str>,
    /// Client mode when neither progress nor animate applies (default still).
    pub mode: Option<&'a str>,
}

impl Session {
    /// Set a variable for the processes spawned from now on.
    pub fn set_env(&mut self, name: &str, value: &str) {
        self.env.retain(|(k, _)| k != name);
        self.env.push((name.to_owned(), value.to_owned()));
    }

    fn env_var(&self, name: &str) -> Option<&str> {
        self.env
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    /// Start a bench surface client and wait for its first `enter`.
    pub fn surface(&mut self, timeout: Duration, options: Surface) -> Result<Kid> {
        let content = options
            .content
            .unwrap_or(if options.animate { "video" } else { "terminal" });
        let mut extra = Vec::new();

        if self.env_var("WM_BENCH_CONTENT").is_none() {
            extra.push(("WM_BENCH_CONTENT".to_owned(), content.to_owned()));
        }

        if self.env_var("WM_BENCH_DAMAGE").is_none() {
            extra.push((
                "WM_BENCH_DAMAGE".to_owned(),
                options.damage.unwrap_or("auto").to_owned(),
            ));
        }

        let mode = match (options.progress, options.animate) {
            (true, _) => "gated",
            (false, true) => "animate",
            _ => options.mode.unwrap_or("still"),
        };

        let stdin = if options.progress { Io::Pipe } else { Io::Null };
        let bench = self.bench.clone();
        let client = self.spawn(
            &bench,
            &["surface", mode],
            &extra,
            [stdin, Io::Pipe, Io::Log],
        )?;
        client.receive(Some("enter"), timeout)?;

        Ok(client)
    }

    /// Open the windows a grab scenario needs; return the pointer grab point (x, y).
    pub fn grab_target(
        &mut self,
        timeout: Duration,
        size: &str,
        scenario: &str,
    ) -> Result<(i64, i64)> {
        let (width, height) = parse_size(size)?;

        if LAYERED.contains(&scenario) {
            let first = Surface {
                animate: true,
                content: Some("terminal"),
                damage: Some("line"),
                ..Surface::default()
            };

            self.surface(timeout, first)?;
            self.set_env("WM_BENCH_SIZE", &format!("{}x{}", width / 2, height / 2));
            self.surface(
                timeout,
                Surface {
                    content: Some("browser"),
                    ..Surface::default()
                },
            )?;
            self.set_env("WM_BENCH_SIZE", size);
            self.send("Super+t")?;
        } else {
            self.surface(
                timeout,
                Surface {
                    content: Some("browser"),
                    ..Surface::default()
                },
            )?;
        }

        Ok((width / 2, height / 2))
    }
}

pub fn parse_size(size: &str) -> Result<(i64, i64)> {
    let (w, h) = size
        .split_once('x')
        .ok_or_else(|| format!("bad size {size}"))?;

    Ok((
        w.parse().map_err(|_| format!("bad size {size}"))?,
        h.parse().map_err(|_| format!("bad size {size}"))?,
    ))
}

/// `count` pointer x positions: a bounded random walk with brief retraces.
pub fn sweep(start: i64, width: i64, count: usize) -> Vec<i64> {
    let mut rng = PyRandom::new(SWEEP_SEED);
    let (mut position, mut direction) = (start, 1);
    let lower = 0.max(start - width / SWEEP_RANGE_DIVISOR);
    let upper = (width - 1).min(start + width / SWEEP_RANGE_DIVISOR);
    let mut out = Vec::with_capacity(count);

    for index in 0..count {
        // Briefly retrace part of each sweep, as when adjusting a window edge.
        if RETRACE_STEPS.contains(&(index % RETRACE_PERIOD)) {
            direction = -direction;
        }

        let step = rng.randint(1, MAX_STEP_PIXELS);

        if !(lower..=upper).contains(&(position + step * direction)) {
            direction = -direction;
        }

        position = lower.max(upper.min(position + step * direction));
        out.push(position);
    }

    out
}

/// Line protocol to the bench `pointer` child; every command returns a timestamp.
pub struct PointerClient {
    kid: Kid,
    timeout: Duration,
}

impl PointerClient {
    pub fn start(session: &mut Session, timeout: Duration) -> Result<PointerClient> {
        let bench = session.bench.clone();
        let kid = session.spawn(&bench, &["pointer"], &[], [Io::Pipe, Io::Pipe, Io::Log])?;
        kid.receive(Some("ready"), timeout)?;

        Ok(PointerClient { kid, timeout })
    }

    /// Send one command; return the injection timestamp in nanoseconds.
    pub fn command(&mut self, line: &str) -> Result<i64> {
        self.kid.write(&format!("{line}\n"))?;
        let reply = self.kid.receive(None, self.timeout)?;

        reply
            .parse()
            .map_err(|_| format!("pointer reply {reply:?}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_is_bounded_and_deterministic() {
        let walk = sweep(960, 1920, 40);
        assert_eq!(walk, sweep(960, 1920, 40));
        assert!(walk.iter().all(|x| (960 - 384..=960 + 384).contains(x)));
        assert_ne!(walk[0], 960);
    }

    #[test]
    fn size_parses() {
        assert_eq!(parse_size("1920x1080").unwrap(), (1920, 1080));
        assert!(parse_size("wide").is_err());
    }
}
