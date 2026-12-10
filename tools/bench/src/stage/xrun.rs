//! The X authority and clients of a private session, and key and focus timing over them.

use super::kids::{prefixed, wait_exit, which};
use super::launch::Io;
use super::lines::Kid;
use super::session::{Session, TraceEvent, WARMUP};
use crate::common::Result;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const CUBE_FRAMES_PER_SECOND: f64 = 20.0;

pub type Times = BTreeMap<&'static str, Vec<i64>>;

/// One private session's X authority and the compositor it names.
pub struct XRun {
    authority: PathBuf,
    pub compositor: u32,
}

/// Every transitive child pid of `pid`.
fn descendants(pid: u32) -> Vec<u32> {
    let mut found = Vec::new();
    let tasks = fs::read_dir(format!("/proc/{pid}/task"))
        .into_iter()
        .flatten();

    for task in tasks.flatten() {
        let text = fs::read_to_string(task.path().join("children")).unwrap_or_default();

        for child in text
            .split_whitespace()
            .filter_map(|c| c.parse::<u32>().ok())
        {
            found.push(child);
            found.extend(descendants(child));
        }
    }

    found
}

pub fn number(text: &str) -> Result<i64> {
    text.parse().map_err(|_| format!("bad number {text:?}"))
}

/// First `name` event stamp after `stamp`.
pub fn following(times: &Times, name: &str, stamp: i64) -> Result<i64> {
    let list = times.get(name).ok_or_else(|| format!("no {name} events"))?;

    list.iter()
        .copied()
        .find(|at| *at > stamp)
        .ok_or_else(|| format!("no {name} event after {stamp}"))
}

/// Timestamps of the traced events of interest, by event name.
pub fn trace_times(trace: &[TraceEvent]) -> Times {
    let wanted = ["focus", "frame", "map", "x_map_request"];
    let mut times: Times = wanted.iter().map(|name| (*name, Vec::new())).collect();

    for event in trace {
        // Rows have exactly three fields: stamp, name and a one-word argument.
        let one_word = !event.arg.is_empty() && !event.arg.contains(char::is_whitespace);

        if let Some(list) = times.get_mut(event.name.as_str()).filter(|_| one_word) {
            list.push(event.stamp);
        }
    }

    times
}

impl XRun {
    pub fn new(session: &Session) -> Result<XRun> {
        let mut found = fs::read_dir(&session.path)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with("wm-X") && name.ends_with(".auth"));
        let name = found.next().ok_or("no X authority file")?;

        if found.next().is_some() {
            return Err("several X authority files".into());
        }

        let stem = name.trim_end_matches(".auth");
        let pid: u32 = stem
            .rsplit('-')
            .next()
            .and_then(|p| p.parse().ok())
            .ok_or_else(|| format!("bad X authority {name}"))?;

        // The authority is named for the compositor that created the private socket.
        if pid != session.wm.pid() && !descendants(session.wm.pid()).contains(&pid) {
            return Err("foreign X authority".into());
        }

        Ok(XRun {
            authority: session.path.join(name),
            compositor: pid,
        })
    }

    fn display(&self) -> String {
        let stem = self
            .authority
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy();
        let display = stem.split('-').nth(1).unwrap_or_default();

        display.trim_start_matches('X').to_owned()
    }

    pub fn run_cube(&self, session: &mut Session, frames: usize) -> Result<()> {
        let cube = which("vkcube").ok_or("vkcube not found")?;
        let mut env = vec![
            ("DISPLAY".to_owned(), format!(":{}", self.display())),
            (
                "XAUTHORITY".to_owned(),
                self.authority.display().to_string(),
            ),
        ];

        if let Some(mesa) = std::env::var_os("WM_APPS_MESA") {
            let icd = Path::new(&mesa).join("share/vulkan/icd.d");
            let mut files: Vec<String> = fs::read_dir(icd)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "json"))
                .map(|p| p.display().to_string())
                .collect();
            files.sort();
            env.push(("VK_DRIVER_FILES".into(), files.join(":")));
        }

        let args = [
            "--wsi",
            "xcb",
            "--present_mode",
            "2",
            "--c",
            &frames.to_string(),
        ];
        let mut client = session.spawn(&cube, &args, &env, [Io::Null, Io::Log, Io::Log])?;
        let limit = session.timeout.as_secs_f64() + frames as f64 / CUBE_FRAMES_PER_SECOND;
        let status = wait_exit(&mut client, Duration::from_secs_f64(limit))?;

        status
            .success()
            .then_some(())
            .ok_or("vkcube XCB failed".into())
    }

    /// Start an X11 client; return it with its connect timestamp.
    pub fn client(&self, session: &mut Session, work: &str, count: usize) -> Result<(Kid, i64)> {
        let bench = session.bench.clone();
        let args = [
            "xsurface".to_owned(),
            self.compositor.to_string(),
            work.to_owned(),
            count.to_string(),
        ];
        let kid = session.spawn(&bench, &args, &[], [Io::Pipe, Io::Pipe, Io::Log])?;
        let line = kid.receive(None, session.timeout)?;
        let (tag, stamp) = line
            .split_once(' ')
            .ok_or_else(|| format!("bad line {line:?}"))?;

        if tag != "connect" {
            return Err(format!("expected connect, got {line:?}"));
        }

        kid.receive(Some("enter"), session.timeout)?;

        Ok((kid, number(stamp)?))
    }
}

/// Key injection to client receipt, after warm-up.
pub fn measure_keys(session: &mut Session, client: &Kid, iterations: usize) -> Result<Vec<f64>> {
    let mut samples = Vec::new();

    for index in 0..iterations + WARMUP {
        let sent = session.send("a")?;
        let line = prefixed(client, "key ", session.timeout)?;
        let received = number(line.split_whitespace().nth(1).unwrap_or_default())?;

        if index >= WARMUP {
            samples.push((received - sent) as f64);
        }
    }

    Ok(samples)
}

/// Switch focus between the native and X client; return post-warm-up send times.
pub fn alternate_focus(
    session: &mut Session,
    clients: [&Kid; 2],
    keys: [&str; 2],
    iterations: usize,
) -> Result<Vec<i64>> {
    let mut sends = Vec::new();

    for index in 0..iterations + WARMUP {
        let turn = index % 2;
        let sent = session.send(keys[turn])?;
        clients[turn].receive(Some("enter"), session.timeout)?;

        if index >= WARMUP {
            sends.push(sent);
        }
    }

    Ok(sends)
}
