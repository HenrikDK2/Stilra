//! Poll and stop only processes owned by this session; pipe handles do not own children.

use super::{Session, track};
use crate::common::Result;
use std::fs::{self, File};
use std::io;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

impl Session {
    /// Retain original evidence when the caller cannot copy it; processes still stop on drop.
    pub fn retain_files(&mut self) -> &std::path::Path {
        self.retain_files = true;
        &self.path
    }

    pub fn client_alive(&self, pid: u32) -> Result<bool> {
        self.client_index(pid)?;
        // Do not reap an exited leader while its descendants still own the process group.
        let state = process_state(pid)?
            .ok_or_else(|| format!("owned client {pid} disappeared before reaping"))?;
        Ok(!matches!(state.0, 'Z' | 'X'))
    }

    /// Kill and reap a fixture before claiming its resources have been released.
    pub fn terminate_client(&mut self, pid: u32, timeout: Duration) -> Result<()> {
        let index = self.client_index(pid)?;
        let status = Command::new("kill")
            .args(["-KILL", "--", &format!("-{pid}")])
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("kill client group {pid}: {e}"))?;
        if !status.success() && group_alive(pid)? {
            return Err(format!("kill client group {pid}: {status}"));
        }
        let deadline = Instant::now() + timeout;
        while group_alive(pid)? {
            if Instant::now() >= deadline {
                return Err(format!(
                    "client group {pid} did not exit within {timeout:?}"
                ));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        wait_exit(
            &mut self.children[index],
            deadline.saturating_duration_since(Instant::now()),
        )?;
        // wait_exit already reaped the leader; wait returns its cached status immediately.
        self.children
            .swap_remove(index)
            .wait()
            .map_err(|e| e.to_string())?;
        track(pid, false);
        Ok(())
    }

    fn client_index(&self, pid: u32) -> Result<usize> {
        if pid == self.wm_pid {
            return Err("the compositor is not a fixture client".into());
        }
        self.children
            .iter()
            .position(|child| child.id() == pid)
            .ok_or_else(|| format!("client {pid} is not owned by this session"))
    }
}

fn process_state(pid: u32) -> Result<Option<(char, u32)>> {
    let stat = File::open(format!("/proc/{pid}/stat"));
    let Some(text) = read_stat(stat).map_err(|error| format!("client state {pid}: {error}"))?
    else {
        return Ok(None);
    };
    parse_state(&text)
}

/// State and process group from the text of a `/proc/PID/stat`.
fn parse_state(text: &str) -> Result<Option<(char, u32)>> {
    let (_, fields) = text.rsplit_once(") ").ok_or("invalid process stat")?;
    let mut fields = fields.split_whitespace();
    let state = fields
        .next()
        .and_then(|value| value.chars().next())
        .ok_or("missing process state")?;
    let group = fields.nth(1).ok_or("missing process group")?;
    // The kernel reports this for a process it is just releasing.
    if group == "-1" {
        return Ok(None);
    }
    let group = group.parse().map_err(|e| format!("process group: {e}"))?;
    Ok(Some((state, group)))
}

/// What reading `/proc/PID/stat` reports when the process ended after it was opened.
const ESRCH: i32 = 3;

/// The text of a `/proc/PID/stat`, or `None` when the process is gone.
fn read_stat(stat: io::Result<File>) -> io::Result<Option<String>> {
    match stat.and_then(io::read_to_string) {
        Ok(text) => Ok(Some(text)),
        Err(error)
            if error.kind() == io::ErrorKind::NotFound || error.raw_os_error() == Some(ESRCH) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

fn group_alive(group: u32) -> Result<bool> {
    for entry in fs::read_dir("/proc").map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse().ok())
        else {
            continue;
        };
        if process_state(pid)?
            .is_some_and(|(state, owner)| owner == group && !matches!(state, 'Z' | 'X'))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn wait_exit(child: &mut Child, timeout: Duration) -> Result<()> {
    let deadline = Instant::now() + timeout;
    loop {
        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "client {} did not exit within {timeout:?}",
                child.id()
            ));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{client::Pipes, fixture_io::Scratch};
    use std::path::Path;

    #[test]
    fn dropped_handles_and_exited_leaders_retain_owned_descendants_until_cleanup() {
        for exit in [false, true] {
            descendant_fixture(exit);
        }
    }

    fn descendant_fixture(exit: bool) {
        let root = Scratch::new("owned-client").unwrap();
        let mut session = empty_session(&root);
        let command = if exit {
            "sleep 30 & echo \"$!\"; exit 0"
        } else {
            "sleep 30 & echo \"$!\"; wait"
        };
        let mut handle = session
            .spawn(
                Path::new("sh"),
                &["-c", command],
                &[],
                Pipes {
                    stdin: false,
                    stdout: true,
                    stderr: false,
                },
            )
            .unwrap();
        let descendant: u32 = handle.wait_stdout("").unwrap().trim().parse().unwrap();
        let pid = handle.pid;
        drop(handle);
        if exit {
            let deadline = Instant::now() + Duration::from_secs(2);
            while session.client_alive(pid).unwrap() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(!session.client_alive(pid).unwrap());
            assert!(super::super::GROUPS.lock().unwrap().contains(&pid));
        } else {
            assert!(session.client_alive(pid).unwrap());
            assert!(wait_exit(&mut session.children[0], Duration::ZERO).is_err());
        }
        assert_eq!(session.children.len(), 1);
        assert!(group_alive(pid).unwrap());
        session
            .terminate_client(pid, Duration::from_secs(2))
            .unwrap();
        assert!(session.children.is_empty());
        assert!(!group_alive(pid).unwrap());
        assert!(
            process_state(descendant)
                .unwrap()
                .is_none_or(|(state, _)| matches!(state, 'Z' | 'X'))
        );
        assert!(
            session
                .terminate_client(pid, Duration::from_secs(2))
                .is_err()
        );
    }

    #[test]
    fn a_process_that_ends_between_opening_and_reading_its_state_is_gone() {
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        let stat = File::open(format!("/proc/{}/stat", child.id()));
        assert!(stat.is_ok());
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(read_stat(stat).unwrap(), None);
    }

    #[test]
    fn a_process_being_released_has_no_group_and_is_gone() {
        assert_eq!(parse_state("7 (a) b) S 1 7 7 0").unwrap(), Some(('S', 7)));
        assert_eq!(parse_state("7 (sleep) X 0 -1 -1 0").unwrap(), None);
        assert!(parse_state("7 (sleep) S 1 seven").is_err());
    }

    fn empty_session(root: &Scratch) -> Session {
        Session {
            path: root.path().to_owned(),
            wm_pid: 0,
            bin: root.path().into(),
            wm: root.path().join("unused"),
            env: vec![],
            children: vec![],
            retain_files: false,
            wm_stdout: None,
            wm_stderr: None,
        }
    }

    #[test]
    fn retaining_failure_files_does_not_retain_live_processes() {
        let root = Scratch::new("retained-client").unwrap();
        let mut session = empty_session(&root);
        let handle = session
            .spawn(
                Path::new("sleep"),
                &["30"],
                &[],
                Pipes {
                    stdin: false,
                    stdout: false,
                    stderr: false,
                },
            )
            .unwrap();
        let pid = handle.pid;
        drop(handle);
        fs::write(root.path().join("evidence"), "available capture").unwrap();
        assert_eq!(session.retain_files(), root.path());
        drop(session);
        assert!(process_state(pid).unwrap().is_none());
        assert_eq!(
            fs::read_to_string(root.path().join("evidence")).unwrap(),
            "available capture"
        );
    }
}
