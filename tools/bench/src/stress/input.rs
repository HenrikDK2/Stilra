//! The keyboard and pointer injectors that drive a stress run.

use super::{fixtures, memory, peers};
use crate::client::{Pipes, Proc};
use crate::common::Result;
use crate::session::Session;
use std::path::Path;
use std::time::{Duration, Instant};

/// Keyboard stream and pointer injector, with the timed pointer roundtrips.
pub(super) struct Input {
    pub(super) keys: Proc,
    pub(super) pointer: Proc,
    pub(super) size: (i32, i32),
    pub(super) at: (i32, i32),
    pub(super) lags: Vec<f64>,
    pub(super) sent: Vec<u64>,
    pub(super) memory: Option<memory::Context>,
    /// Set by `--fixtures`: records input, timers and commits as the run goes.
    pub(super) fixtures: Option<fixtures::Recorder>,
    /// Processes besides the compositor whose use each phase reports.
    pub(super) peers: peers::Peers,
}

impl Input {
    pub(super) fn start(session: &mut Session, bin: &Path, size: &str, scale: f64) -> Result<Self> {
        let (w, h) = size.split_once('x').ok_or("--size takes WxH")?;
        let parse = |v: &str| v.parse::<f64>().map_err(|e| e.to_string());
        // The pointer works in logical output pixels.
        let size = ((parse(w)? / scale) as i32, (parse(h)? / scale) as i32);
        let tool = bin.join("wm-bench");
        let piped = Pipes {
            stdin: true,
            stdout: true,
            stderr: false,
        };

        let mut keys = session.spawn(&tool, &["stream"], &[], piped)?;
        keys.wait_stdout("ready")?;
        let extent = vec![("WM_BENCH_SIZE".to_owned(), format!("{}x{}", size.0, size.1))];
        let mut pointer = session.spawn(&tool, &["pointer"], &extent, piped)?;
        pointer.wait_stdout("ready")?;

        Ok(Self {
            keys,
            pointer,
            size,
            at: (size.0 / 2, size.1 / 2),
            lags: Vec::new(),
            sent: Vec::new(),
            memory: None,
            fixtures: None,
            peers: Vec::new(),
        })
    }

    /// Move the pointer and time the compositor's roundtrip.
    pub(super) fn point(&mut self, x: i32, y: i32) -> Result<()> {
        let started = Instant::now();
        self.motion(x, y)?;
        self.lags.push(started.elapsed().as_secs_f64() * 1000.0);
        Ok(())
    }

    pub(super) fn motion(&mut self, x: i32, y: i32) -> Result<u64> {
        self.at = (x.clamp(0, self.size.0 - 1), y.clamp(0, self.size.1 - 1));
        self.command(&format!("move {} {}", self.at.0, self.at.1))
    }

    /// The pointer stream acknowledges only after a compositor roundtrip.
    pub(super) fn command(&mut self, command: &str) -> Result<u64> {
        if let Some(recorder) = &mut self.fixtures {
            recorder.pointer(command);
        }
        self.pointer.send(&format!("{command}\n"))?;
        self.pointer
            .wait_stdout("")?
            .trim()
            .parse::<u64>()
            .map_err(|e| format!("pointer acknowledgement: {e}"))
    }

    /// Drain the stream even outside the trials so long runs cannot fill its pipe.
    pub(super) fn tap(&mut self, combo: &str, interval_ms: u64) -> Result<()> {
        if let Some(recorder) = &mut self.fixtures {
            recorder.key(combo);
            recorder.sleep("key-interval", interval_ms);
        }
        self.keys.send(&format!("{combo}\n"))?;
        let stamp = self.keys.wait_stdout("")?;
        self.sent.push(
            stamp
                .trim()
                .parse()
                .map_err(|e| format!("keyboard timestamp: {e}"))?,
        );
        std::thread::sleep(Duration::from_millis(interval_ms));
        Ok(())
    }

    /// Press `combo`, let it act, then probe the loop with a one-pixel nudge.
    pub(super) fn key(&mut self, combo: &str, settle_ms: u64) -> Result<()> {
        self.tap(combo, settle_ms)?;
        let (x, y) = self.at;

        self.point(x + 1, y)
    }

    pub(super) fn drag(&mut self, x: i32, y: i32) -> Result<()> {
        self.command(&format!("drag left {x} {y}"))?;
        self.point(x + self.size.0 / 8, y + self.size.1 / 8)?;
        self.command("button left up").map(|_| ())
    }
}
