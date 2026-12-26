//! User-space instructions per process over the whole workload, when perf can attach.

use crate::common::Result;
use crate::compile::measure::{parse_perf, perf_available};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::os::unix::process::ExitStatusExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Result file inside the capture: one process name and instruction count per line.
pub const FILE: &str = "instructions.tsv";

pub struct Counters(Vec<Counter>);

pub(crate) struct Counter {
    name: String,
    child: Child,
    file: PathBuf,
}

/// Attach one perf stat to wm and the panel. An unavailable host keeps CPU seconds.
pub fn start(out: &Path, wm: u32, peers: &[(&str, u32)]) -> Result<Option<Counters>> {
    if !perf_available() {
        println!("instructions: perf unavailable here; run records CPU seconds only");
        return Ok(None);
    }

    let watched = std::iter::once(("wm", wm))
        .chain(peers.iter().copied().filter(|(name, _)| *name == "panel"));
    attach(out, watched, spawn).map(Some)
}

fn spawn(pid: u32, file: &Path) -> std::io::Result<Child> {
    Command::new("perf")
        .args(["stat", "-x,", "-e", "instructions:u", "-p"])
        .arg(pid.to_string())
        .arg("-o")
        .arg(file)
        .stdout(Stdio::null())
        .spawn()
}

fn attach<'a>(
    out: &Path,
    watched: impl Iterator<Item = (&'a str, u32)>,
    spawn: impl Fn(u32, &Path) -> std::io::Result<Child>,
) -> Result<Counters> {
    let mut runs = Vec::new();
    for (name, pid) in watched {
        let file = out.join(format!("perf-{name}.txt"));
        let child =
            spawn(pid, &file).map_err(|error| format!("start perf for {name} ({pid}): {error}"))?;
        runs.push(Counter {
            name: name.to_owned(),
            child,
            file,
        });
    }
    Ok(Counters(runs))
}

impl Counter {
    pub(crate) fn for_startup(pid: u32, file: PathBuf) -> Result<Self> {
        let child =
            spawn(pid, &file).map_err(|error| format!("start perf for client {pid}: {error}"))?;
        Ok(Self {
            name: format!("client {pid}"),
            child,
            file,
        })
    }

    pub(crate) fn finish(mut self) -> Result<u64> {
        self.interrupt()?;
        let count = self.result(Instant::now() + Duration::from_secs(5))?;
        fs::remove_file(&self.file).map_err(|error| format!("{}: {error}", self.file.display()))?;
        Ok(count)
    }

    fn interrupt(&mut self) -> Result<()> {
        if let Some(status) = self.child.try_wait().map_err(|error| error.to_string())? {
            return Err(format!(
                "perf for {} exited before the workload ended: {status}",
                self.name
            ));
        }

        let pid = i32::try_from(self.child.id()).map_err(|error| error.to_string())?;
        crate::signal::send(pid, 2)
            .map_err(|error| format!("interrupt perf for {}: {error}", self.name))
    }

    fn result(&mut self, deadline: Instant) -> Result<u64> {
        loop {
            let status = self.child.try_wait().map_err(|error| error.to_string())?;
            if let Some(status) = status {
                if !status.success() && status.signal() != Some(2) && status.code() != Some(130) {
                    return Err(format!(
                        "perf for {} failed: {status} ({})",
                        self.name,
                        self.file.display()
                    ));
                }

                let text = fs::read_to_string(&self.file)
                    .map_err(|error| format!("{}: {error}", self.file.display()))?;
                return parse_perf(&text)
                    .ok_or_else(|| format!("{} has no instruction count", self.file.display()));
            }

            if Instant::now() >= deadline {
                return Err(format!("perf for {} did not stop", self.name));
            }

            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Counter {
    fn drop(&mut self) {
        let stopped = match self.child.try_wait() {
            Ok(Some(_)) => Ok(()),
            _ => self
                .child
                .kill()
                .and_then(|()| self.child.wait().map(|_| ())),
        };

        if let Err(error) = stopped {
            eprintln!("cleanup perf for {}: {error}", self.name);
        }
    }
}

impl Counters {
    /// Interrupt every counter before waiting for any. Publish the whole capture's counts together.
    pub fn stop(mut self, capture: &Path) -> Result<()> {
        let mut errors = Vec::new();
        for counter in &mut self.0 {
            if let Err(error) = counter.interrupt() {
                errors.push(error);
            }
        }

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut lines = String::new();
        if errors.is_empty() {
            for counter in &mut self.0 {
                match counter.result(deadline) {
                    Ok(count) => {
                        let _ = writeln!(lines, "{}\t{count}", counter.name);
                    }
                    Err(error) => errors.push(error),
                }
            }
        }

        if !errors.is_empty() {
            return Err(errors.join("\n"));
        }

        let path = capture.join(FILE);
        fs::write(&path, lines).map_err(|error| format!("{}: {error}", path.display()))?;
        for counter in &self.0 {
            fs::remove_file(&counter.file)
                .map_err(|error| format!("{}: {error}", counter.file.display()))?;
        }
        Ok(())
    }
}

pub fn parse(text: &str) -> Result<BTreeMap<String, u64>> {
    let mut rows = BTreeMap::new();
    for line in text.lines() {
        let (name, count) = line
            .split_once('\t')
            .ok_or_else(|| format!("invalid {FILE} row {line:?}"))?;
        let count = count
            .trim()
            .parse::<u64>()
            .map_err(|error| format!("{FILE} count for {name:?}: {error}"))?;
        if name.is_empty() || rows.insert(name.to_owned(), count).is_some() {
            return Err(format!("{FILE}: invalid or duplicate process {name:?}"));
        }
    }

    if rows.is_empty() {
        return Err(format!("{FILE}: no instruction counts"));
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture_io::Scratch;
    use std::cell::Cell;

    #[test]
    fn instruction_files_require_complete_unique_process_counts() {
        let rows = parse("wm\t1500000000\npanel\t0\n").unwrap();
        assert_eq!(rows["wm"], 1_500_000_000);
        assert_eq!(rows["panel"], 0);
        for invalid in ["", "wm\tNaN", "wm\t1\nwm\t2", "broken"] {
            assert!(parse(invalid).is_err());
        }
    }

    #[test]
    fn partial_attachment_reaps_the_first_counter() {
        let dir = Scratch::new("instructions-").unwrap();
        let pid = Cell::new(0);
        let result = attach(
            dir.path(),
            [("wm", 10), ("panel", 11)].into_iter(),
            |target, _| {
                if target == 11 {
                    return Err(std::io::Error::other("injected spawn failure"));
                }

                let child = Command::new("sleep").arg("30").spawn()?;
                pid.set(child.id());
                Ok(child)
            },
        );
        assert!(result.err().unwrap().contains("injected spawn failure"));
        assert!(!Path::new(&format!("/proc/{}", pid.get())).exists());
    }
}
