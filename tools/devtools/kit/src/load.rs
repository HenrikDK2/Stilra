//! `load N -- CMD...`: run CMD beside N busy loops, then list its slowest tests.

use std::collections::BTreeMap;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::{Outcome, code_byte, root, say, sayln, spawn, split_command, timing};

/// Slowest tests shown.
const SHOWN: usize = 10;
/// Log lines shown when the command fails.
const TAIL: usize = 30;

/// The loop count before `--`.
fn loops(before: &[String]) -> Result<usize, String> {
    match before {
        [n] => n.parse().map_err(|_| format!("`{n}` is not a loop count")),
        _ => Err("usage: just load N -- CMD...".to_string()),
    }
}

/// Spins until `stop` is set.
fn busy(stop: &AtomicBool) {
    let mut n = 0u64;
    while !stop.load(Ordering::Relaxed) {
        n = std::hint::black_box(n.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1));
    }
}

struct Spinners {
    stop: Arc<AtomicBool>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Spinners {
    fn start(
        count: usize,
        spawn: impl Fn(Arc<AtomicBool>) -> std::io::Result<std::thread::JoinHandle<()>>,
    ) -> Result<Self, String> {
        let mut spinners = Self {
            stop: Arc::new(AtomicBool::new(false)),
            threads: Vec::new(),
        };
        for index in 0..count {
            let thread = spawn(Arc::clone(&spinners.stop))
                .map_err(|error| format!("start busy loop {}: {error}", index + 1))?;
            spinners.threads.push(thread);
        }
        Ok(spinners)
    }

    fn finish(&mut self) -> Result<(), String> {
        self.stop.store(true, Ordering::Relaxed);
        let mut panicked = false;
        for thread in self.threads.drain(..) {
            panicked |= thread.join().is_err();
        }

        (!panicked)
            .then_some(())
            .ok_or_else(|| "a busy loop panicked".into())
    }
}

impl Drop for Spinners {
    fn drop(&mut self) {
        if let Err(error) = self.finish() {
            eprintln!("{error}");
        }
    }
}

/// Run the command while the owned threads spin. Startup failure joins those already running.
fn under_load(
    count: usize,
    command: &[String],
    name: &str,
) -> Result<(i32, String, String), String> {
    let log = spawn::log_path(&root()?, name)?;
    let mut spinners = Spinners::start(count, |stop| {
        std::thread::Builder::new().spawn(move || busy(&stop))
    })?;
    let mut cmd = Command::new(&command[0]);
    cmd.args(&command[1..]).envs(timing::NEXTEST_ENV);
    let result = spawn::logged(&mut cmd, &log);
    spinners.finish()?;
    let (code, text) = result?;
    Ok((code, text, log.display().to_string()))
}

pub fn main(args: &[String], out: &mut String) -> Outcome {
    let (before, command) = split_command(args)?;
    let count = loops(before)?;
    let (code, text, log) = under_load(count, command, "load")?;
    let mut times = BTreeMap::new();
    timing::record(&mut times, &text);
    let ranked = timing::ranked(&times);
    sayln!(
        out,
        "load: {count} busy loops; `{}` exited {code}; log {log}",
        command.join(" ")
    );
    if ranked.is_empty() {
        sayln!(
            out,
            "load: no timed tests in the output (is CMD cargo nextest?)"
        );
    } else {
        say!(
            out,
            "slowest of {}:\n{}",
            ranked.len(),
            timing::show(&ranked[..ranked.len().min(SHOWN)])
        );
    }
    if code != 0 {
        say!(out, "{}", spawn::tail(&text, TAIL));
    }
    Ok(code_byte(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_count_before_the_command() {
        assert_eq!(loops(&["4".to_string()]), Ok(4));
        assert!(loops(&["four".to_string()]).is_err());
        assert!(loops(&[]).is_err());
        assert!(loops(&["1".to_string(), "2".to_string()]).is_err());
    }

    #[test]
    fn partial_start_joins_the_running_spinners() {
        let attempts = std::cell::Cell::new(0);
        let stopped = Arc::new(AtomicBool::new(false));
        let result = Spinners::start(4, |stop| {
            let attempt = attempts.get();
            attempts.set(attempt + 1);
            if attempt == 1 {
                return Err(std::io::Error::other("injected startup failure"));
            }

            let stopped = Arc::clone(&stopped);
            std::thread::Builder::new().spawn(move || {
                busy(&stop);
                stopped.store(true, Ordering::Relaxed);
            })
        });
        assert!(result.err().unwrap().contains("busy loop 2"));
        assert!(stopped.load(Ordering::Relaxed));
    }

    #[test]
    fn spinners_stop_when_told() {
        let stop = AtomicBool::new(true);
        busy(&stop);
    }
}
