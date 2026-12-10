//! PipeWire consumers on a portal stream: `wm-bench portal cast` opens the ScreenCast session
//! through the real frontend and runs the consumer with the remote fd inherited.

use super::sandbox::{Output, Sandbox, TIMEOUT};
use crate::common::Result;
use crate::frame::{signal, wait_exit};
use crate::stage::public::Lines;
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

const SOURCE: &str = "scripts/bench/share_real_consumer.c";

/// share_real_consumer.c built next to the release dir (`share-real/consumer`).
pub fn build(bin: &Path) -> Result<PathBuf> {
    let output = bin
        .parent()
        .ok_or("release dir has no parent")?
        .join("share-real/consumer");
    std::fs::create_dir_all(output.parent().ok_or("no parent")?).map_err(|e| e.to_string())?;
    let flags = Command::new("pkg-config")
        .args(["--cflags", "--libs", "libpipewire-0.3"])
        .output()
        .map_err(|e| format!("pkg-config: {e}"))?;

    if !flags.status.success() {
        return Err("pkg-config libpipewire-0.3 failed".into());
    }

    let flags = String::from_utf8_lossy(&flags.stdout).into_owned();
    let source = crate::common::repo::root().join(SOURCE);
    let status = Command::new("cc")
        .args(["-O2", "-Wall", "-Wextra", "-Wno-unused-parameter", "-o"])
        .arg(&output)
        .arg(source)
        .args(flags.split_whitespace())
        .status()
        .map_err(|e| format!("cc: {e}"))?;

    status
        .success()
        .then_some(output)
        .ok_or_else(|| "building share_real_consumer.c failed".into())
}

/// `key=value` words after the event name of one consumer line.
pub fn fields(text: &str) -> BTreeMap<String, String> {
    text.split_whitespace()
        .skip(1)
        .filter_map(|word| word.split_once('='))
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}

/// A program running on a portal stream, behind its `wm-bench portal cast` helper.
pub struct Cast {
    /// The program's pid (stopped with SIGTERM) and the helper's (exits after Session.Close).
    pub pid: u32,
    helper: u32,
    lines: Lines,
}

impl Cast {
    /// Starts `program` on a new cast of `output`; `{fd}` and `{serial}` fill in its args.
    pub fn open(
        sandbox: &mut Sandbox,
        name: &str,
        program: &[String],
        output: (u32, u32),
        stderr: Output,
    ) -> Result<Cast> {
        let tool = sandbox.bin.join("wm-bench").display().to_string();
        let address = sandbox.address.clone();
        let mut args = vec![tool.as_str(), "portal", "cast", &address, "--"];
        args.extend(program.iter().map(String::as_str));
        let child = sandbox.command(name, &args, &[], Output::Pipe, stderr)?;
        let helper = child.id();
        let stdout = child.stdout.take().ok_or("cast helper has no stdout")?;
        let lines = Lines::spawn(stdout, helper);
        let mut streams = Vec::new();

        let pid = loop {
            let line = lines.next(TIMEOUT, "the portal cast")?;
            let words = fields(&line);

            if line.starts_with("stream ") {
                streams.push(words);
            } else if line.starts_with("spawned ") {
                break words
                    .get("pid")
                    .and_then(|pid| pid.parse().ok())
                    .ok_or(line)?;
            } else {
                return Err(format!("cast helper said {line:?}"));
            }
        };

        let [stream] = streams.as_slice() else {
            return Err(format!("expected one stream, got {streams:?}"));
        };

        // `size` is the source in compositor coordinates, not the stream's pixels.
        let size = format!("{}x{}", output.0, output.1);

        if stream.get("size") != Some(&size)
            || stream.get("source_type").map(String::as_str) != Some("1")
        {
            return Err(format!("stream {stream:?} is not monitor {size}"));
        }

        eprintln!("  stream {stream:?}");

        Ok(Cast { pid, helper, lines })
    }

    /// Everything the program prints until it exits; its exit status follows.
    pub fn rest(&self) -> Result<(String, i32)> {
        let mut text = String::new();

        while let Ok(line) = self.lines.next(TIMEOUT, "the cast program") {
            text.push_str(&line);
            text.push('\n');
        }

        Ok((text, wait_exit(self.helper, TIMEOUT)?))
    }
}

/// share_real_consumer.c on a portal fd; reads its event lines with a deadline.
pub struct Consumer {
    cast: Cast,
    /// Every event line, for the logs saved on failure.
    transcript: File,
}

impl Consumer {
    pub fn start(
        sandbox: &mut Sandbox,
        binary: &Path,
        output: (u32, u32),
        probes: &[(u32, u32)],
        dmabuf: bool,
    ) -> Result<Consumer> {
        let mut program = vec![binary.display().to_string()];

        if dmabuf {
            program.push("--dmabuf".into());
        }

        program.extend(["{fd}".into(), "{serial}".into()]);
        program.extend(probes.iter().map(|(x, y)| format!("{x},{y}")));
        let cast = Cast::open(sandbox, "consumer", &program, output, Output::Log)?;
        let transcript = OpenOptions::new()
            .create(true)
            .append(true)
            .open(sandbox.root.join("logs/consumer.out"))
            .map_err(|e| e.to_string())?;

        Ok(Consumer { cast, transcript })
    }

    pub fn line(&mut self) -> Result<String> {
        let line = self.cast.lines.next(TIMEOUT, "consumer").map_err(|error| {
            match error.starts_with("timed out") {
                true => "consumer stalled".to_owned(),
                false => format!("consumer exited: {error}"),
            }
        })?;
        let _ = writeln!(self.transcript, "{line}");

        Ok(line)
    }

    pub fn expect(&mut self, kind: &str) -> Result<String> {
        loop {
            let text = self.line()?;

            if text.starts_with("state error") {
                return Err(text);
            }

            if text.starts_with(&format!("{kind} ")) {
                return Ok(text);
            }
        }
    }

    pub fn frame(&mut self) -> Result<BTreeMap<String, String>> {
        Ok(fields(&self.expect("frame")?))
    }

    pub fn stop(self) -> Result<()> {
        signal(self.cast.pid, "TERM")?;
        wait_exit(self.cast.helper, TIMEOUT).map(drop)
    }
}
