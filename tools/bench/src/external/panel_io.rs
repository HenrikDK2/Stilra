//! Reading the panel's trace and driving it through `wm-bench` pointer and key streams.

use super::{wait_match, wait_re};
use crate::client::Proc;
use crate::common::Result;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;

/// Nanoseconds spent per profiled stage.
pub type Profile = RefCell<BTreeMap<String, u64>>;

/// Scheduler runtime in ns and context switches of the main thread.
pub fn schedstat(pid: u32) -> Result<(u64, u64)> {
    let text = fs::read_to_string(format!("/proc/{pid}/schedstat")).map_err(|e| e.to_string())?;
    let mut fields = text.split_whitespace();
    let mut next = || -> Result<u64> {
        fields
            .next()
            .and_then(|field| field.parse().ok())
            .ok_or_else(|| format!("bad schedstat {text:?}"))
    };

    let cpu = next()?;
    next()?;

    Ok((cpu, next()?))
}

/// A `Name: value` record of a procfs file.
pub fn metric(pid: u32, name: &str, file: &str) -> Result<u64> {
    let text = fs::read_to_string(format!("/proc/{pid}/{file}")).map_err(|e| e.to_string())?;

    text.lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))
        .and_then(|rest| rest.split_whitespace().next()?.parse().ok())
        .ok_or_else(|| format!("/proc/{pid}/{file} has no {name}"))
}

/// The sample at `fraction` of the sorted `samples`, as the Python `ceil` index.
pub fn percentile(samples: &[u64], fraction: f64) -> u64 {
    let at = (fraction * samples.len() as f64).ceil() as usize;

    samples[at.max(1) - 1]
}

/// The running panel; its standard error is the trace.
pub struct Panel {
    pub proc: Proc,
}

impl Panel {
    pub fn pid(&self) -> u32 {
        self.proc.pid
    }

    pub fn line(&mut self, pattern: &'static str) -> Result<String> {
        wait_re(self.proc.stderr.as_mut().ok_or("panel stderr")?, pattern)
    }

    /// Wait for the commit of `expected` widgets; returns paint time and buffer bytes.
    pub fn wait_redraw(
        &mut self,
        expected: usize,
        profile: Option<&Profile>,
    ) -> Result<(u64, u64)> {
        let stream = self.proc.stderr.as_mut().ok_or("panel stderr")?;
        let message = wait_match(stream, "widget-redraw", |text| {
            let mut words = text.split_whitespace();

            if let (Some(profile), Some("profile"), Some(stage), Some(cost)) =
                (profile, words.next(), words.next(), words.next())
            {
                *profile.borrow_mut().entry(stage.to_owned()).or_insert(0) +=
                    cost.parse::<u64>().unwrap_or(0);
            }

            text.starts_with("widget-redraw ")
        })?;
        let fields: Vec<&str> = message.split_whitespace().collect();
        let [_, count, cost, buffers] = fields[..] else {
            return Err(format!("bad widget-redraw {message:?}"));
        };

        if count.parse::<usize>() != Ok(expected) {
            return Err(format!("expected {expected} widgets: {message}"));
        }

        self.line("panel-frame-ready")?;
        let number = |text: &str| {
            text.parse()
                .map_err(|_| format!("bad number in {message:?}"))
        };

        Ok((number(cost)?, number(buffers)?))
    }
}

/// A `wm-bench` driver: commands on stdin, one numeric reply per pointer command on stdout.
pub struct Driver {
    pub proc: Proc,
}

impl Driver {
    pub fn command(&mut self, text: &str) -> Result<()> {
        self.proc.send(&format!("{text}\n"))
    }

    /// Wait for the numeric reply of one pointer command.
    pub fn reply(&mut self) -> Result<()> {
        let stream = self.proc.stdout.as_mut().ok_or("driver stdout")?;
        wait_re(stream, r"^\d+").map(|_| ())
    }

    /// Send a pointer command and wait for its reply.
    pub fn run(&mut self, text: &str) -> Result<()> {
        self.command(text)?;

        self.reply()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_use_the_ceiling_index() {
        let samples: Vec<u64> = (1..=100).collect();

        assert_eq!(percentile(&samples, 0.50), 50);
        assert_eq!(percentile(&samples, 0.99), 99);
        assert_eq!(percentile(&[7], 0.5), 7);
    }

    #[test]
    fn procfs_records_are_parsed() {
        let pid = std::process::id();

        assert!(metric(pid, "VmHWM", "status").expect("status") > 0);
        assert!(schedstat(pid).is_ok());
    }
}
