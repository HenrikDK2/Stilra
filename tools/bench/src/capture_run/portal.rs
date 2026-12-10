//! Portal stream rows of bench-capture: wm_share_v1 copies, compose under a share, idle.
//!
//! The test portal is the flow-client `share-portal` mode driven through two FIFOs (port of
//! share_portal.py): one command per line, exactly one reply line each.

use super::client::{CONTENTS, VULKAN, WARMUP, content, dimensions, events};
use super::client::{Rows, micros, pointer_move, surface};
use crate::common::Result;
use crate::fixture_io::Scratch;
use crate::proc::sample;
use crate::session::Session;
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

/// `key=value` words as a map; other words are skipped.
pub fn fields(words: &[&str]) -> BTreeMap<String, String> {
    words
        .iter()
        .filter_map(|word| word.split_once('='))
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}

/// The helper process wm spawned, reached through its command and reply FIFOs.
pub struct Portal {
    commands: File,
    replies: BufReader<File>,
}

impl Portal {
    /// Opening blocks until wm has spawned the helper; the order (commands, then replies)
    /// matches the helper's.
    fn connect(directory: &Path) -> Result<Portal> {
        let commands = OpenOptions::new()
            .write(true)
            .open(directory.join("cmd"))
            .map_err(|e| format!("portal cmd fifo: {e}"))?;
        let replies = File::open(directory.join("out")).map_err(|e| format!("portal out: {e}"))?;
        let mut portal = Portal {
            commands,
            replies: BufReader::new(replies),
        };

        let environment = portal.read()?;

        if !environment.starts_with("portal env") {
            return Err(format!("unexpected portal greeting {environment:?}"));
        }

        portal.read()?;

        Ok(portal)
    }

    fn read(&mut self) -> Result<String> {
        let mut text = String::new();
        let count = self
            .replies
            .read_line(&mut text)
            .map_err(|e| e.to_string())?;

        if count == 0 {
            return Err("portal helper closed its reply FIFO".into());
        }

        Ok(text.trim_end_matches('\n').to_owned())
    }

    pub fn cmd(&mut self, text: &str) -> Result<String> {
        self.commands
            .write_all(format!("{text}\n").as_bytes())
            .map_err(|e| e.to_string())?;

        self.read()
    }

    pub fn ok(&mut self, text: &str) -> Result<()> {
        let reply = self.cmd(text)?;

        if reply != "ok" {
            return Err(format!("portal `{text}` answered {reply:?}"));
        }

        Ok(())
    }

    /// Create a session; returns the negotiated fields.
    pub fn negotiate(&mut self, text: &str) -> Result<BTreeMap<String, String>> {
        let reply = self.cmd(text)?;
        let words: Vec<&str> = reply.split_whitespace().collect();

        if words.first() != Some(&"negotiated") {
            return Err(format!("portal session answered {reply:?}"));
        }

        Ok(fields(&words[2.min(words.len())..]))
    }

    /// Wait for the session's next frame without dumping its pixels.
    pub fn frame(&mut self, name: &str) -> Result<()> {
        let reply = self.cmd(&format!("wait-ready {name}"))?;

        if !reply.starts_with(&format!("ready {name}")) {
            return Err(format!("portal frame answered {reply:?}"));
        }

        Ok(())
    }
}

/// A headless session whose portal is the test helper. The FIFOs live in their own directory
/// because they must exist before wm starts.
pub struct PortalSession {
    pub portal: Portal,
    pub session: Session,
    _scratch: Scratch,
}

pub fn portal_session(
    bin: &Path,
    extra: &[&str],
    env: &[(&str, &str)],
    config: &str,
) -> Result<PortalSession> {
    let scratch = Scratch::new("wm-portal-").map_err(|e| e.to_string())?;
    let directory = scratch.path();

    for name in ["cmd", "out"] {
        let status = Command::new("mkfifo")
            .arg(directory.join(name))
            .status()
            .map_err(|e| format!("mkfifo: {e}"))?;

        if !status.success() {
            return Err(format!("mkfifo {name} failed"));
        }
    }

    // The helper stays out of WAYLAND_DEBUG: its lines would interleave with the panel's.
    let helper = bin.join("examples/flow-client");
    let command = format!(
        "env -u WAYLAND_DEBUG {} share-portal {d}/cmd {d}/out {d}",
        helper.display(),
        d = directory.display()
    );
    let mut vars = vec![("WM_PORTAL", command.as_str())];
    vars.extend_from_slice(env);
    let session = Session::start(bin, extra, &vars, Some(config))?;
    let portal = Portal::connect(directory)?;

    Ok(PortalSession {
        portal,
        session,
        _scratch: scratch,
    })
}

/// Which surface a portal copy run shares.
pub struct PortalCopies<'a> {
    pub size: &'a str,
    pub content: &'a str,
    pub stream: &'a str,
    pub embedded: bool,
    pub window: bool,
}

/// Copy and worker microseconds per wm_share_v1 frame at `stream` size (native or half).
pub fn portal_copies(
    bin: &Path,
    case: &PortalCopies,
    frames: usize,
) -> Result<(Vec<f64>, Vec<f64>)> {
    debug_assert!(CONTENTS.contains(&case.content));
    let mut env = vec![("WM_BENCH_SIZE", case.size)];
    env.extend(content(case.content));
    let (mut width, mut height) = dimensions(case.size)?;

    if case.stream == "half" {
        (width, height) = (width / 2, height / 2);
    }

    let mut shared = portal_session(bin, &["--size", case.size], &env, "")?;
    let PortalSession {
        portal, session, ..
    } = &mut shared;
    let mut animated = surface(session, "animate")?;
    animated.wait_stdout("enter")?;

    if case.embedded {
        pointer_move(session, bin, None, (200, 200))?;
    }

    if case.window {
        let picker = portal.cmd("picker")?;
        let words: Vec<&str> = picker.split_whitespace().collect();
        let toplevels = fields(&words).remove("toplevels").unwrap_or_default();
        let handle = toplevels.split(':').next().unwrap_or_default();

        if handle.is_empty() || !handle.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!("picker offered no toplevel: {picker:?}"));
        }

        portal.ok(&format!("source out toplevel {handle}"))?;
    } else {
        portal.ok("source out output WM-1")?;
    }

    let cursor = if case.embedded { 2 } else { 1 };
    let offer = portal.negotiate(&format!("session bench out {cursor} 0 {width} {height}"))?;

    if offer.get("stream") != Some(&format!("{width}x{height}")) {
        return Err(format!("negotiated {offer:?}, expected {width}x{height}"));
    }

    portal.cmd("pool bench 4")?;

    for index in 0..frames + WARMUP {
        portal.ok(&format!("arm bench {}", index % 4))?;
        portal.frame("bench")?;
    }

    let trace = session.finish()?;

    delivered_rows(&trace, frames, case.window)
}

fn delivered_rows(trace: &Rows, frames: usize, window: bool) -> Result<(Vec<f64>, Vec<f64>)> {
    let rows: Vec<&Vec<String>> = events(trace, "capture-frame").skip(WARMUP).collect();

    if rows.len() != frames {
        return Err(format!(
            "delivered {} frames, expected {frames}",
            rows.len()
        ));
    }

    if window
        && !trace
            .iter()
            .any(|row| row.join(" ").contains("src=toplevel:"))
    {
        return Err("no toplevel source in the trace".into());
    }

    let copy = rows
        .iter()
        .map(|row| micros(row, 5, "copy-ns="))
        .collect::<Result<_>>()?;
    let worker = rows
        .iter()
        .map(|row| micros(row, 6, "worker-ns="))
        .collect::<Result<_>>()?;

    Ok((copy, worker))
}

/// Display compose microseconds of full-damage photo, with or without an output portal stream.
///
/// The stream re-arms at once after every frame: worker copies overlap every compose.
pub fn share_compose(
    bin: &Path,
    size: &str,
    shared: bool,
    frames: usize,
    border: Option<bool>,
) -> Result<Vec<f64>> {
    let mut env = vec![("WM_BENCH_SIZE", size), ("WM_BENCH_COMPOSE", "1")];
    env.extend(content("full"));
    let mut extra = vec!["--size", size];
    let mut config = String::new();
    let mut timing = "compose-ns";

    if let Some(border) = border {
        extra.extend(["--renderer", "vulkan"]);
        env.extend(VULKAN);
        config = format!(
            "screenshare {{\n border = {}\n}}\n",
            if border { "yes" } else { "no" }
        );
        timing = "gpu-compose-ns";
    }

    let mut running = portal_session(bin, &extra, &env, &config)?;
    let PortalSession {
        portal, session, ..
    } = &mut running;
    let mut animated = surface(session, "animate")?;
    animated.wait_stdout("enter")?;

    if shared {
        portal.ok("source out output WM-1")?;
        let offer = portal.negotiate("session bench out 1 0 0 0")?;
        portal.cmd("pool bench 4")?;

        if offer.get("serial").is_none_or(String::is_empty) {
            return Err(format!("no serial negotiated: {offer:?}"));
        }

        for index in 0..frames + WARMUP {
            portal.ok(&format!("arm bench {}", index % 4))?;
            portal.frame("bench")?;
        }
    } else {
        // Unshared, the photo animates at the output rate meanwhile.
        std::thread::sleep(Duration::from_secs(1));
    }

    let trace = session.finish()?;
    let nanos: Vec<f64> = events(&trace, timing)
        .skip(WARMUP)
        .map(|row| micros(row, 1, ""))
        .collect::<Result<_>>()?;

    if nanos.is_empty() {
        return Err(format!("no {timing} rows"));
    }

    Ok(nanos)
}

/// Wakeups per second and PSS (KiB) while a portal capture is armed on static content.
pub fn portal_idle(bin: &Path, size: &str) -> Result<(i64, i64)> {
    let mut running = portal_session(bin, &["--size", size], &[("WM_BENCH_SIZE", size)], "")?;
    let PortalSession {
        portal, session, ..
    } = &mut running;
    let mut still = surface(session, "still")?;
    still.wait_stdout("enter")?;
    portal.ok("source out output WM-1")?;
    portal.negotiate("session idle out 1 0 0 0")?;
    portal.cmd("pool idle 4")?;
    portal.ok("arm idle 0")?;
    portal.frame("idle")?;
    portal.ok("arm idle 0")?;
    let before = sample(session.wm_pid)?;
    std::thread::sleep(Duration::from_secs(1));
    let after = sample(session.wm_pid)?;
    let trace = session.finish()?;

    if !trace
        .iter()
        .any(|row| row.first().is_some_and(|name| name == "capture-idle"))
    {
        return Err("capture never went idle".into());
    }

    Ok((after.voluntary - before.voluntary, after.pss_kib))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_keep_key_value_words_only() {
        let map = fields(&["negotiated", "stream=1920x1080", "serial=7", "a=b=c"]);

        assert_eq!(map.get("stream").map(String::as_str), Some("1920x1080"));
        assert_eq!(map.get("a").map(String::as_str), Some("b=c"));
        assert_eq!(map.len(), 3);
    }
}
