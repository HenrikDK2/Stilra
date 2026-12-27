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
use std::process::Command;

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

    pub fn start(
        session: &Session,
        extra: &[(&str, &str)],
        perf: bool,
        cli: Option<PathBuf>,
        out: &Path,
    ) -> Result<Self> {
        Self::start_owned(
            session,
            extra,
            perf,
            cli,
            bounded::Settings {
                timeout: std::time::Duration::from_secs(60),
                out,
                label: "stress",
            },
        )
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
        let command = self.run(self.stop_args);
        self.bounded
            .as_mut()
            .ok_or("profile collector was never started")?
            .stop(command)
    }
}

impl Drop for Collector {
    fn drop(&mut self) {
        if !self.stopped
            && self.bounded.is_some()
            && let Err(error) = self.stop()
        {
            eprintln!("profile cleanup: {error}");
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
