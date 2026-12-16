//! WM startup handshake with bounded diagnostic tails and waits.

use super::Session;
use super::streams::{Streams, TAIL_BYTES};
use crate::common::Result;
use std::fmt::Write as _;
use std::process::Child;
use std::time::{Duration, Instant};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
const EXIT_GRACE: Duration = Duration::from_millis(100);
const POLL: Duration = Duration::from_millis(5);

impl Session {
    pub(super) fn spawn_wm(&mut self, extra: &[&str], env: &[(&str, &str)]) -> Result<()> {
        let layers = env
            .iter()
            .find(|(k, _)| *k == "VK_LOADER_LAYERS_DISABLE")
            .map_or("*", |(_, v)| v);
        let mut wm_env = vec![("VK_LOADER_LAYERS_DISABLE".to_owned(), layers.to_owned())];
        wm_env.push((
            "STILRA_STARTUP_MARKS".to_owned(),
            self.path.join("wm-marks").display().to_string(),
        ));
        wm_env.push((
            "WM_TEST_VIRTUAL_INPUT".to_owned(),
            self.bin.join("wm-bench").display().to_string(),
        ));
        let selection = "VK_LOADER_DRIVERS_SELECT";
        let overridden = [selection, "VK_DRIVER_FILES", "VK_ICD_FILENAMES"]
            .iter()
            .any(|name| std::env::var_os(name).is_some() || self.lookup(name).is_some());
        if !overridden {
            if self.lookup("WM_COPY_FLOW_NODE") == Some("0") {
                self.env.push((selection.into(), Some("lvp_icd*".into())));
            } else if self.lookup("WM_VK_RENDER_NODE") == Some("0") {
                wm_env.push((selection.into(), "lvp_icd*".into()));
            }
        }
        let mut args: Vec<std::ffi::OsString> = [
            "--backend",
            "headless",
            "--socket",
            "wm-test",
            "--size",
            "320x240",
        ]
        .iter()
        .map(Into::into)
        .collect();
        args.extend([
            "--dump".into(),
            self.path.join("frame").into(),
            "--trace".into(),
            self.path.join("trace").into(),
        ]);
        args.extend(extra.iter().map(Into::into));
        let wm = self.wm.clone();
        let (mut streams, io) = Streams::new(&self.path)
            .map_err(|error| format!("prepare wm startup capture: {error}"))?;
        self.wm_pid = self.spawn_io(&wm, &args, &wm_env, io)?.pid;
        let child = self.children.last_mut().ok_or("wm child")?;
        handshake(child, &mut streams, STARTUP_TIMEOUT)?;
        let (stdout, stderr) = streams.finish().map_err(|error| error.to_string())?;
        self.wm_stdout = Some(stdout);
        self.wm_stderr = Some(stderr);
        Ok(())
    }
}

pub(super) fn handshake(child: &mut Child, streams: &mut Streams, timeout: Duration) -> Result<()> {
    wait_ready(child, streams, timeout).map_err(|reason| failure(child, streams, &reason))
}

fn wait_ready(child: &mut Child, streams: &mut Streams, timeout: Duration) -> Result<()> {
    let deadline = Instant::now() + timeout;
    let mut exited = None;
    loop {
        streams
            .stderr
            .drain()
            .map_err(|error| format!("read wm stderr: {error}"))?;
        if streams.stdout.ready()? {
            return Ok(());
        }
        if child
            .try_wait()
            .map_err(|error| format!("poll wm exit: {error}"))?
            .is_some()
            && exited.get_or_insert_with(Instant::now).elapsed() >= EXIT_GRACE
        {
            return Err("wm exited before its \"wm-test\" ready line".into());
        }
        if Instant::now() >= deadline {
            return Err("timed out waiting for \"wm-test\"".into());
        }
        std::thread::sleep(POLL);
    }
}

fn failure(child: &mut Child, streams: &mut Streams, reason: &str) -> String {
    let deadline = Instant::now() + EXIT_GRACE;
    let mut status = "wm still running at startup failure".to_owned();
    let mut log_error = None;
    loop {
        if let Err(error) = streams.stderr.drain() {
            log_error = Some(error.to_string());
        }
        match child.try_wait() {
            Ok(Some(exit)) => {
                status = format!("wm exited with {exit}");
                if streams.stderr.closed || log_error.is_some() {
                    break;
                }
            }
            Ok(None) => {}
            Err(error) => {
                status = format!("wm exit status unavailable: {error}");
                break;
            }
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(POLL);
    }
    let mut message = format!("wm startup failed: {reason}\n{status}");
    let output = streams.stdout.tail();
    if !output.is_empty() {
        let _ = write!(message, "\nwm stdout (last {TAIL_BYTES} bytes):\n{output}");
    }
    match streams.stderr.tail() {
        Ok(tail) if tail.is_empty() => message.push_str("\nwm stderr: (empty)"),
        Ok(tail) => {
            let _ = write!(message, "\nwm stderr (last {TAIL_BYTES} bytes):\n{tail}");
        }
        Err(error) => {
            let _ = write!(message, "\nread saved wm stderr: {error}");
        }
    }
    if let Some(error) = log_error {
        let _ = write!(message, "\nread wm stderr: {error}");
    }
    message
}
