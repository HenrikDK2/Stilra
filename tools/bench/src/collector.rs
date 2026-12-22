//! The profile collector (`stilra-profile start|stop`) run against a bench session; its
//! folder holds `report.md` and `report.json`, the same evidence the owner's profile key saves.

mod bounded;
mod owned;
mod preserve;
mod scan;
#[cfg(test)]
mod tests;

use crate::common::{Result, repo};
use crate::env::base_env;
use crate::session::Session;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub struct Collector {
    command: PathBuf,
    env: Vec<(String, Option<String>)>,
    /// Capture folder printed by `start`.
    pub folder: PathBuf,
    stopped: bool,
    stop_args: &'static [&'static str],
    bounded: Option<bounded::Bounded>,
}

impl Collector {
    fn run(&self, verb: &[&str]) -> Command {
        let mut command = Command::new(&self.command);
        command.args(verb);

        for (name, value) in &self.env {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }

        command
    }

    /// Start recording `session`; `perf` adds sampled call stacks of the compositor.
    /// `cli` overrides where `stilra-profile` is found (see `profile_cli`).
    pub fn start(
        session: &Session,
        extra: &[(&str, &str)],
        perf: bool,
        cli: Option<PathBuf>,
    ) -> Result<Self> {
        let mut collector = Self::configured(session, extra, cli)?;

        let verb: &[&str] = if perf {
            &["start"]
        } else {
            &["start", "--no-perf"]
        };

        // stderr stays inherited: the collector's worker keeps it open after `start` exits.
        let output = collector
            .run(verb)
            .stderr(Stdio::inherit())
            .output()
            .map_err(|e| e.to_string())?;

        if !output.status.success() {
            return Err("profile start failed".into());
        }

        collector.folder = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());

        Ok(collector)
    }

    fn configured(session: &Session, extra: &[(&str, &str)], cli: Option<PathBuf>) -> Result<Self> {
        let mut env = base_env(&session.path);
        // Automation never answers the stop's workload question.
        env.push(("STILRA_PROFILE_NO_PROMPT".to_owned(), Some("1".to_owned())));
        env.extend(
            extra
                .iter()
                .map(|(k, v)| ((*k).to_owned(), Some((*v).to_owned()))),
        );
        Ok(Self {
            command: cli
                .filter(|cli| cli.is_file())
                .map_or_else(|| profile_cli(repo::root()), Ok)?,
            env,
            folder: PathBuf::new(),
            stopped: false,
            stop_args: &["stop"],
            bounded: None,
        })
    }

    /// Keep the full profile folder without creating an upload archive in the
    /// temporary session home. This applies to early-error cleanup as well.
    pub fn without_archive(mut self) -> Self {
        self.stop_args = &["stop", "--no-zip"];
        self
    }

    pub fn stop(&mut self) -> Result<()> {
        self.stopped = true;
        let mut command = self.run(self.stop_args);
        if let Some(bounded) = &mut self.bounded {
            return bounded.stop(command);
        }
        let status = command
            .stdout(Stdio::null())
            .status()
            .map_err(|e| e.to_string())?;

        status
            .success()
            .then_some(())
            .ok_or_else(|| "profile stop failed".into())
    }
}

impl Drop for Collector {
    fn drop(&mut self) {
        if !self.stopped {
            if self.bounded.is_some() {
                let _ = self.stop();
                return;
            }
            let _ = self
                .run(self.stop_args)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

/// The Rust `stilra-profile` collector CLI (STILRA_PROFILE_BIN, else the cargo target dir).
fn profile_cli(root: &Path) -> Result<PathBuf> {
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or(root.join("target"), PathBuf::from);
    let cli = std::env::var_os("STILRA_PROFILE_BIN")
        .map_or(target.join("debug/stilra-profile"), PathBuf::from);

    if cli.is_file() {
        return Ok(cli);
    }

    Err(format!(
        "stilra-profile not found at {}; build it (cargo build -p stilra-profile) \
         or set STILRA_PROFILE_BIN",
        cli.display()
    ))
}
