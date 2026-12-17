//! Hidden-mode readiness and acknowledgements have bounded waits, including partial lines.

#[cfg(test)]
mod tests;

use super::{Input, Result, Session};
use crate::client::{Pipes, Proc};
use std::io::{BufRead, Read};
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(8);
const LINE_BYTES: u64 = 64 * 1024;

pub(super) struct Replies(Receiver<Result<String>>);

impl Replies {
    fn new(mut reader: impl BufRead + Send + 'static) -> Self {
        let (sender, receiver) = mpsc::sync_channel(16);
        std::thread::spawn(move || {
            loop {
                let mut line = String::new();
                let result = reader.by_ref().take(LINE_BYTES + 1).read_line(&mut line);
                if line.len() as u64 > LINE_BYTES {
                    let _ = sender.send(Err("fixture stdout line exceeds 65536 bytes".into()));
                    break;
                }
                let finished = !matches!(result, Ok(count) if count > 0);
                let event = match result {
                    Ok(0) => Err("fixture stdout closed".into()),
                    Ok(_) => Ok(line),
                    Err(error) => Err(format!("fixture stdout: {error}")),
                };
                if sender.send(event).is_err() || finished {
                    break;
                }
            }
        });
        Self(receiver)
    }

    fn wait(&self, needle: &str, timeout: Duration) -> Result<String> {
        let deadline = Instant::now() + timeout;
        let mut last = String::new();
        loop {
            let line = self
                .0
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|error| {
                    format!("fixture waiting for {needle:?}: {error}; last line {last:?}")
                })??;
            if needle.is_empty() || line.trim() == needle {
                return Ok(line);
            }
            last = line;
            if Instant::now() >= deadline {
                return Err(format!(
                    "fixture waiting for {needle:?} timed out; last line {last:?}"
                ));
            }
        }
    }

    pub(super) fn tap(&self, input: &mut Input, combo: &str) -> Result<()> {
        // Only two short commands are sent, each after the preceding acknowledgement.
        input.keys.send(&format!("{combo}\n"))?;
        let stamp = self.wait("", TIMEOUT)?;
        input.sent.push(
            stamp
                .trim()
                .parse()
                .map_err(|e| format!("keyboard timestamp: {e}"))?,
        );
        Ok(())
    }
}

pub(super) fn start(
    session: &mut Session,
    bin: &Path,
    size: &str,
    scale: f64,
) -> Result<(Input, Replies)> {
    let (w, h) = size.split_once('x').ok_or("--size takes WxH")?;
    let parse = |value: &str| value.parse::<f64>().map_err(|error| error.to_string());
    let logical = (parse(w)? / scale, parse(h)? / scale);
    if ![logical.0, logical.1]
        .into_iter()
        .all(|value| value.is_finite() && value >= 1.0 && value <= i32::MAX as f64)
    {
        return Err("hidden-workspace requires positive finite logical output dimensions".into());
    }
    let size = (logical.0 as i32, logical.1 as i32);
    let tool = bin.join("wm-bench");
    let (keys, replies) = stream(session, &tool, "stream", &[])?;
    let extent = [("WM_BENCH_SIZE".into(), format!("{}x{}", size.0, size.1))];
    let (pointer, _) = stream(session, &tool, "pointer", &extent)?;
    Ok((
        Input {
            keys,
            pointer,
            size,
            at: (size.0 / 2, size.1 / 2),
            lags: vec![],
            sent: vec![],
            memory: None,
            fixtures: None,
            peers: vec![],
        },
        replies,
    ))
}

fn stream(
    session: &mut Session,
    tool: &Path,
    mode: &str,
    environment: &[(String, String)],
) -> Result<(Proc, Replies)> {
    let mut process = session.spawn(
        tool,
        &[mode],
        environment,
        Pipes {
            stdin: true,
            stdout: true,
            stderr: false,
        },
    )?;
    let replies = Replies::new(process.stdout.take().ok_or("missing fixture stdout")?);
    replies
        .wait("ready", TIMEOUT)
        .map_err(|error| format!("{mode} readiness: {error}"))?;
    Ok((process, replies))
}
