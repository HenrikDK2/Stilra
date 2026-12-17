//! `wait-text FILE TEXT [SECONDS]`: wait until a log file contains `TEXT`.

use std::path::Path;
use std::time::{Duration, Instant};
use stilra_tool_common::Result;

pub const POLL: Duration = Duration::from_millis(25);

/// Poll until `path` exists and contains `text`, or `limit` passes.
pub fn wait_text(path: &Path, text: &str, limit: Duration) -> Result<()> {
    let deadline = Instant::now() + limit;

    loop {
        let found =
            std::fs::read(path).is_ok_and(|bytes| String::from_utf8_lossy(&bytes).contains(text));

        if found {
            return Ok(());
        }

        if Instant::now() >= deadline {
            return Err(format!("log relay missed {text:?} in {}", path.display()));
        }

        std::thread::sleep(POLL);
    }
}

pub fn run(args: &[String]) -> Result<()> {
    let [file, text, rest @ ..] = args else {
        return Err("usage: wait-text FILE TEXT [SECONDS]".to_string());
    };
    let seconds: u64 = match rest.first() {
        Some(value) => value
            .parse()
            .map_err(|_| format!("bad timeout {value:?}"))?,
        None => 90,
    };

    wait_text(Path::new(file), text, Duration::from_secs(seconds))
}
