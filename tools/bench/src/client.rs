//! Client processes of a benchmark session: pipes, line waits.

use crate::common::Result;
use std::io::{BufRead, BufReader, Write};
use std::process::{ChildStderr, ChildStdin, ChildStdout, Stdio};

/// How a client's standard streams are connected.
#[derive(Clone, Copy)]
pub struct Pipes {
    pub stdin: bool,
    pub stdout: bool,
    pub stderr: bool,
}

/// Unrequested streams are inherited, as the Python harness left them.
pub fn piped(on: bool) -> Stdio {
    if on { Stdio::piped() } else { Stdio::inherit() }
}

/// A running client with the pipes the benchmark asked for.
pub struct Proc {
    pub pid: u32,
    pub stdin: Option<ChildStdin>,
    pub stdout: Option<BufReader<ChildStdout>>,
    pub stderr: Option<BufReader<ChildStderr>>,
}

impl Proc {
    /// Send one line to the client's stdin.
    pub fn send(&mut self, text: &str) -> Result<()> {
        let stdin = self.stdin.as_mut().ok_or("client has no stdin pipe")?;
        stdin
            .write_all(text.as_bytes())
            .and_then(|()| stdin.flush())
            .map_err(|e| e.to_string())
    }

    pub fn wait_stdout(&mut self, needle: &str) -> Result<String> {
        wait_line(
            self.stdout.as_mut().ok_or("client has no stdout pipe")?,
            needle,
        )
    }

    pub fn wait_stderr(&mut self, needle: &str) -> Result<String> {
        wait_line(
            self.stderr.as_mut().ok_or("client has no stderr pipe")?,
            needle,
        )
    }
}

/// Read lines until one contains `needle`; the error carries the last lines read.
pub fn wait_line(stream: &mut impl BufRead, needle: &str) -> Result<String> {
    let mut tail: Vec<String> = Vec::new();
    let mut raw = Vec::new();

    loop {
        raw.clear();

        if stream
            .read_until(b'\n', &mut raw)
            .map_err(|e| e.to_string())?
            == 0
        {
            return Err(format!("EOF waiting for {needle:?}\n{}", tail.join("")));
        }

        let text = String::from_utf8_lossy(&raw).into_owned();

        if text.contains(needle) {
            return Ok(text);
        }

        tail.push(text);

        if tail.len() > 48 {
            tail.remove(0);
        }
    }
}
