//! Stage-2 desktop benchmark runtime: the private session, resource windows and the shared
//! context of one run. `suite` selects scenarios; `runner` measures and reports them.

mod args;
pub(super) mod build;
mod capture;
mod churn;
mod churn_check;
mod color;
pub(super) mod commit;
mod components;
pub(super) mod desktop;
mod energy;
mod energy_idle;
mod flips;
mod game;
mod game_input;
mod games;
mod gpu_dmabuf;
mod idle;
mod idle_services;
mod idle_support;
mod kernels;
mod kids;
pub(super) mod launch;
pub(super) mod lines;
mod logtail;
mod measure;
mod more;
mod multimonitor;
mod panel_fixture;
pub(super) mod pointer;
pub mod public;
mod pyrandom;
pub(super) mod renderer_log;
pub(super) mod report;
pub(super) mod resources;
pub(super) mod runner;
mod select;
pub(super) mod session;
mod stage2;
mod startup;
mod startup_app;
mod startup_log;
mod startup_panel;
mod suite;
mod tables;
pub(super) mod trace;
pub(crate) mod wallpaper;
mod wallpaper_frames;
mod xrun;
mod xwayland;

use crate::common::Result;
use resources::{Edge, Window};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

pub use runner::{bench_command, stage2_command};

/// Samples of one measured operation, in nanoseconds (or ns of CPU per frame).
pub type Results = Vec<(String, Vec<f64>)>;
pub type Scenario = fn(&mut Ctx, usize) -> Result<Results>;

/// State of one run: binaries, output size and the `WM_BENCH_*` variables a scenario sets.
pub struct Ctx {
    pub exe: PathBuf,
    pub size: String,
    pub vars: BTreeMap<String, String>,
    pub cache: Option<PathBuf>,
    pub wallpapers: Option<PathBuf>,
    pub timeout: Duration,
    pub window: Option<Window>,
    /// Renderer of every session started, when observing (`bench-ab` scenario runs).
    pub renderers: Option<Vec<renderer_log::Seen>>,
}

impl Ctx {
    pub fn new(exe: PathBuf) -> Ctx {
        let timeout = std::env::var("WM_BENCH_TIMEOUT")
            .ok()
            .and_then(|t| t.parse().ok())
            .unwrap_or(4.0);

        Ctx {
            exe,
            size: "800x600".into(),
            vars: BTreeMap::new(),
            cache: None,
            wallpapers: None,
            timeout: Duration::from_secs_f64(timeout),
            window: None,
            renderers: None,
        }
    }

    pub fn var(&self, name: &str) -> Option<&str> {
        self.vars.get(name).map(String::as_str)
    }

    pub fn set(&mut self, name: &str, value: &str) {
        self.vars.insert(name.to_owned(), value.to_owned());
    }

    /// Run `work` with extra `WM_BENCH_*` variables set, restoring the previous values after.
    pub fn scoped<T>(
        &mut self,
        vars: &[(&str, &str)],
        work: impl FnOnce(&mut Ctx) -> Result<T>,
    ) -> Result<T> {
        let saved: Vec<_> = vars
            .iter()
            .map(|(name, _)| self.vars.get(*name).cloned())
            .collect();

        for (name, value) in vars {
            self.set(name, value);
        }

        let outcome = work(self);

        for ((name, _), old) in vars.iter().zip(saved) {
            match old {
                Some(value) => self.set(name, &value),
                None => {
                    self.vars.remove(*name);
                }
            }
        }

        outcome
    }

    /// Tell the resource window the compositor started or is about to end.
    pub fn observe(&mut self, pid: u32, edge: Edge) -> Result<()> {
        match &mut self.window {
            Some(window) => window.sample(pid, edge, false),
            None => Ok(()),
        }
    }
}
