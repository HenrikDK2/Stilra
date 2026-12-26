//! Move only newly created private captures out before the failed session is removed.

use super::owned::{Owned, POLL};
use crate::common::Result;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(super) struct Retention {
    root: PathBuf,
    before: BTreeSet<PathBuf>,
    out: PathBuf,
    timeout: Duration,
    label: &'static str,
}

impl Retention {
    pub(super) fn new(
        session: &Path,
        out: &Path,
        timeout: Duration,
        label: &'static str,
    ) -> Result<Self> {
        let root = session.join("state/stilra/profiles");
        let before = directories(&root)?;
        let out = out.canonicalize().map_err(|e| e.to_string())?;
        Ok(Self {
            root,
            before,
            out,
            timeout,
            label,
        })
    }

    pub(super) fn stdout(&self) -> PathBuf {
        self.out.join(format!("{}.collector.stdout", self.label))
    }

    pub(super) fn accepts(&self, path: &Path) -> bool {
        path.parent() == Some(self.root.as_path()) && path.is_dir() && !self.before.contains(path)
    }

    pub(super) fn failure(&self, error: &str) -> Result<()> {
        let mut lines = vec![error.to_owned()];
        let kept = self.out.join(format!("{}.collector-failure", self.label));
        let result = self.retain(&kept, &mut lines);
        if let Err(error) = &result {
            lines.push(format!("capture preservation incomplete: {error}"));
        }
        fs::write(
            self.out.join(format!("{}.collector-error.txt", self.label)),
            lines.join("\n") + "\n",
        )
        .map_err(|e| e.to_string())?;
        result
    }

    fn retain(&self, kept: &Path, lines: &mut Vec<String>) -> Result<()> {
        for folder in directories(&self.root)?.difference(&self.before) {
            fs::create_dir_all(kept).map_err(|e| e.to_string())?;
            let target = kept.join(folder.file_name().ok_or("capture directory name")?);
            match fs::rename(folder, &target) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::CrossesDevices => {
                    copy(folder, &target, self.timeout)?;
                }
                Err(error) => return Err(format!("{}: {error}", folder.display())),
            }
            lines.push(format!("partial capture retained at {}", target.display()));
        }
        Ok(())
    }
}

fn directories(root: &Path) -> Result<BTreeSet<PathBuf>> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(error) => return Err(error.to_string()),
    };
    let mut paths = BTreeSet::new();
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            paths.insert(entry.path());
        }
    }
    Ok(paths)
}

fn copy(source: &Path, target: &Path, timeout: Duration) -> Result<()> {
    let mut command = Command::new("cp");
    command
        .args(["-a", "--"])
        .arg(source)
        .arg(target)
        .stdout(Stdio::null());
    let mut owned = Owned::new(source);
    let index = owned.spawn(&mut command)?;
    let deadline = Instant::now() + timeout;
    let result = loop {
        if let Some(status) = owned.status(index)? {
            break if status.success() {
                Ok(())
            } else {
                Err(format!(
                    "copy partial capture to {}: {status}",
                    target.display()
                ))
            };
        }
        if Instant::now() >= deadline {
            break Err(format!(
                "copy partial capture to {} timed out",
                target.display()
            ));
        }
        std::thread::sleep(POLL);
    };
    owned.close()?;
    result
}
