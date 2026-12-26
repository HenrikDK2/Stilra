//! Supervise the profiler worker directly, with deadlines and retained failure evidence.

use super::Collector;
use super::owned::{Owned, POLL};
use super::preserve::Retention;
use crate::common::Result;
use crate::session::Session;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(super) struct Settings<'a> {
    pub timeout: Duration,
    pub out: &'a Path,
    pub label: &'static str,
}

impl Collector {
    /// Bound readiness and finalization while retaining failed captures outside the session.
    pub fn start_bounded(
        session: &Session,
        extra: &[(&str, &str)],
        perf: bool,
        cli: Option<PathBuf>,
        timeout: Duration,
        preserve_out: &Path,
    ) -> Result<Self> {
        Self::start_owned(
            session,
            extra,
            perf,
            cli,
            Settings {
                timeout,
                out: preserve_out,
                label: "hidden-workspace",
            },
        )
    }

    pub(super) fn start_owned(
        session: &Session,
        extra: &[(&str, &str)],
        perf: bool,
        cli: Option<PathBuf>,
        settings: Settings<'_>,
    ) -> Result<Self> {
        let mut collector = Self::configured(session, extra, cli)?;
        collector.stopped = true;
        let (bounded, folder) = start(&collector, &session.path, perf, settings)?;
        collector.folder = folder;
        collector.bounded = Some(bounded);
        collector.stopped = false;
        Ok(collector)
    }

    /// Retain the source capture when reporting/copying failed after collection stopped.
    pub fn preserve_failure(&mut self, reason: &str) -> Result<()> {
        self.stopped = true;
        self.bounded
            .as_mut()
            .ok_or("capture preservation requires a bounded collector")?
            .preserve_failure(reason)
    }
}

pub(super) struct Bounded {
    owned: Owned,
    worker: usize,
    timeout: Duration,
    retention: Retention,
    error: Option<String>,
}

pub(super) fn start(
    collector: &Collector,
    session: &Path,
    perf: bool,
    settings: Settings<'_>,
) -> Result<(Bounded, PathBuf)> {
    let Settings {
        timeout,
        out,
        label,
    } = settings;
    let retention = Retention::new(session, out, timeout, label)?;
    let stdout = File::create(retention.stdout()).map_err(|e| e.to_string())?;
    let mut command = collector.run(&["_worker", if perf { "--perf" } else { "--no-perf" }]);
    command
        .env("STILRA_PROFILE_DIAGNOSTICS", "1")
        // The session owner also removes profiler scratch files after a forced stop.
        .env("TMPDIR", session)
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(Stdio::inherit());
    let mut owned = Owned::new(session);
    let worker = owned.spawn(&mut command)?;
    let mut bounded = Bounded {
        owned,
        worker,
        timeout,
        retention,
        error: None,
    };
    match bounded.ready() {
        Ok(folder) => Ok((bounded, folder)),
        Err(error) => Err(bounded.abort(error)),
    }
}

impl Bounded {
    fn ready(&mut self) -> Result<PathBuf> {
        let deadline = Instant::now() + self.timeout;
        loop {
            let line = readiness(&self.retention.stdout())?;
            if let Some(status) = self.owned.status(self.worker)? {
                return Err(format!("profile worker exited before readiness: {status}"));
            }
            if let Some(line) = line {
                let path = PathBuf::from(line);
                if !self.retention.accepts(&path) {
                    return Err(format!(
                        "profile worker returned invalid capture directory {}",
                        path.display()
                    ));
                }
                return Ok(path);
            }
            if Instant::now() >= deadline {
                return Err(format!("profile start timed out after {:?}", self.timeout));
            }
            std::thread::sleep(POLL);
        }
    }

    pub(super) fn stop(&mut self, mut command: Command) -> Result<()> {
        let result = self.finish(&mut command);
        let result = combine(result, self.owned.close());
        if let Err(error) = &result {
            self.error = Some(error.clone());
        }
        result
    }

    fn finish(&mut self, command: &mut Command) -> Result<()> {
        if let Some(status) = self.owned.status(self.worker)? {
            return Err(format!("profile worker exited before stop: {status}"));
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit());
        let stop = self.owned.spawn(command)?;
        let deadline = Instant::now() + self.timeout;
        loop {
            let stopped = self.owned.status(stop)?;
            let worker = self.owned.status(self.worker)?;
            for (name, status) in [("stop", stopped), ("worker", worker)] {
                if let Some(status) = status.filter(|status| !status.success()) {
                    return Err(format!("profile {name} failed: {status}"));
                }
            }
            if stopped.is_some() && worker.is_some() {
                return Ok(());
            }
            if Instant::now() >= deadline {
                self.owned.diagnose(deadline);
                return Err(format!("profile stop timed out after {:?}", self.timeout));
            }
            std::thread::sleep(POLL);
        }
    }

    fn abort(&mut self, error: String) -> String {
        combine(Err(error.clone()), self.preserve_failure(&error)).unwrap_err()
    }

    fn preserve_failure(&mut self, error: &str) -> Result<()> {
        // Explicit callers handle failure by keeping the session directory; do not retry in Drop.
        self.error = None;
        combine(self.owned.close(), self.retention.failure(error))
    }
}

impl Drop for Bounded {
    fn drop(&mut self) {
        if let Some(error) = self.error.take() {
            // The caller can report the original folder first; then keep any partial files.
            let result = self.preserve_failure(&error);
            if let Err(error) = result {
                eprintln!("profile cleanup: {error}");
            }
        }
    }
}

fn readiness(path: &Path) -> Result<Option<String>> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(65_537)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 65_536 {
        return Err("profile readiness output exceeds 65536 bytes".into());
    }
    let Some(end) = bytes.iter().position(|byte| *byte == b'\n') else {
        return Ok(None);
    };
    let text = std::str::from_utf8(&bytes[..end])
        .map_err(|e| e.to_string())?
        .trim();
    if text.is_empty() {
        return Err("profile worker returned an empty capture directory".into());
    }
    Ok(Some(text.to_owned()))
}

fn combine(result: Result<()>, after: Result<()>) -> Result<()> {
    match (result, after) {
        (result, Ok(())) => result,
        (Ok(()), Err(error)) => Err(error),
        (Err(first), Err(second)) => Err(format!("{first}; {second}")),
    }
}
