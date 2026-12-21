//! End the mixed launch grace period only for this process's toplevel. Missing
//! logs or wrapper processes retain the original delay and final window check.
use super::super::Kind;
use super::{Duration, Frame, Panel};
use std::collections::BTreeMap;

const GRACE: Duration = Duration::from_millis(400);

#[derive(Default)]
pub(super) struct Maps(BTreeMap<(u32, u32), (u32, Kind)>);

fn kind(name: &str) -> Option<Kind> {
    match name {
        "foot" => Some(Kind::Terminal),
        // The app ID, and the executable.
        "files" | "stilra-files" => Some(Kind::Files),
        "firefox" | "firefox-esr" | "firefox-bin" | "firefox-default" | "org.mozilla.firefox" => {
            Some(Kind::Firefox)
        }
        _ => None,
    }
}

impl Maps {
    pub(super) fn observe(&mut self, wm: u32, line: &str) -> Option<Frame> {
        let (prefix, event) = line.split_once(" level=Info component=wm category=")?;
        if prefix.rsplit_once(" pid=")?.1.parse::<u32>().ok()? != wm {
            return None;
        }
        let fields = event.split_once("InnerClientId { id: ")?.1;
        let (id, rest) = fields.split_once(", serial: ")?;
        let serial = rest.split_once(" }")?.0;
        let client = (id.parse().ok()?, serial.parse().ok()?);
        if event.starts_with("client ") && event.ends_with("msg=client connected") {
            let pid = fields
                .split_once("peer_pid=Some(")?
                .1
                .split_once(')')?
                .0
                .parse()
                .ok()?;
            let exe = fields
                .split_once("exe=\"")?
                .1
                .split_once('"')?
                .0
                .rsplit('/')
                .next()?;
            self.0.insert(client, (pid, kind(exe)?));
        } else if event.starts_with("surface ") && event.ends_with("msg=first map") {
            let app = fields
                .split_once("role=\"toplevel\" app_id=Some(\"")?
                .1
                .split_once("\")")?
                .0;
            let (pid, expected) = *self.0.get(&client)?;
            if kind(app)? == expected {
                return Some(Frame::Mapped(pid, expected));
            }
        }
        None
    }
}

pub(in crate::stress) fn pace(panel: Option<&mut Panel>, pid: u32, kind: Kind) {
    if matches!(kind, Kind::Filler(_)) {
        return;
    }
    let Some(panel) = panel else {
        std::thread::sleep(GRACE);
        return;
    };
    let deadline = std::time::Instant::now() + GRACE;
    while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
        match panel.stream.recv_timeout(left) {
            Ok(Frame::Mapped(owner, app)) if (owner, app) == (pid, kind) => return,
            Ok(Frame::Rail(rail)) => panel.rail = rail,
            Ok(_) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                std::thread::sleep(deadline.saturating_duration_since(std::time::Instant::now()));
                return;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return,
        }
    }
}
