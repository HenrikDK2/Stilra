//! The apps measured and the compositor lane each one launches in.

use super::{Duration, Instant, Path, PathBuf, Result, Session};
use super::{
    phase,
    sample::{Counter, Run, counter, drop_caches, kill_group},
    wm,
};
use crate::client::Pipes;
use crate::clock::clock_ns;
use crate::proc::process_cpu_time;
use crate::stress::scene;
use std::fs;

const QUIET: Pipes = Pipes {
    stdin: false,
    stdout: false,
    stderr: false,
};

pub(super) struct App {
    pub name: &'static str,
    /// Surface role the first frame appears under (`scene::ROLES`).
    pub role: &'static str,
    pub binary: &'static str,
    /// `{picture}` becomes the standard wallpaper file.
    pub args: &'static [&'static str],
}

/// The panel starts with the compositor, so it is measured per session start.
pub(super) const PANEL: &str = "panel";

const fn app(
    name: &'static str,
    role: &'static str,
    binary: &'static str,
    args: &'static [&'static str],
) -> App {
    App {
        name,
        role,
        binary,
        args,
    }
}

pub(super) const APPS: &[App] = &[
    app(PANEL, "panel", "stilra-panel", &[]),
    app("wallpaper", "wallpaper", "stilra-wallpaper", &[]),
    app("launcher", "stilra-seek", "stilra-seek", &[]),
    app("files", "files", "stilra-files", &[]),
    app(
        "task-manager",
        "stilra-task-manager",
        "stilra-task-manager",
        &[],
    ),
    app(
        "image-viewer",
        "image-viewer",
        "stilra-image-viewer",
        &["{picture}"],
    ),
];

/// The standard desktop: built-in defaults plus the standard wallpaper.
pub(super) fn standard_config() -> Result<String> {
    let root = crate::common::repo::root();
    let template = fs::read_to_string(root.join("tools/fixtures/standard-config"))
        .map_err(|error| format!("standard-config: {error}"))?;

    Ok(template.replace("{wallpaper}", &picture().display().to_string()))
}

/// The standard wallpaper file.
pub(super) fn picture() -> PathBuf {
    crate::common::repo::root().join("tools/fixtures/wallpaper.png")
}

/// Waits for the compositor's mark of the first buffer the client `owns` committed.
fn wait_applied(session: &Session, owns: &dyn Fn(u32) -> bool, what: &str) -> Result<wm::Wm> {
    let file = session.path.join("wm-marks");
    let deadline = Instant::now() + Duration::from_secs(20);

    let mut seen = 0;

    loop {
        // Parse the marks only when the file grew.
        let len = fs::metadata(&file).map_or(0, |meta| meta.len());

        if len != seen {
            seen = len;

            if let Some(found) = wm::read(&file, owns) {
                return Ok(found);
            }
        }

        if Instant::now() > deadline {
            return Err(format!("{what}: the wm applied no commit"));
        }
        std::thread::sleep(Duration::from_micros(200));
    }
}

/// One binary directory with its own compositor session and XDG cache directory.
pub(super) struct Lane {
    pub label: String,
    bin: PathBuf,
    cache: PathBuf,
    config: String,
    session: Option<Session>,
    runs: usize,
    settle: bool,
}

impl Lane {
    pub(super) fn new(label: &str, bin: &Path, scratch: &Path, config: &str, settle: bool) -> Self {
        Self {
            label: label.to_owned(),
            bin: bin.to_owned(),
            cache: scratch.join(format!("cache-{label}")),
            config: config.to_owned(),
            session: None,
            runs: 0,
            settle,
        }
    }

    fn start(&mut self, extra_config: &str) -> Result<()> {
        let cache = self.cache.display().to_string();
        let spec = scene::spec()?;
        let path = format!(
            "{}:{}",
            self.bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let env = [
            ("XDG_CACHE_HOME", Some(cache.as_str())),
            ("WM_TEST_STRESS", Some(spec.as_str())),
            ("PATH", Some(path.as_str())),
        ];

        self.session = Some(Session::start_env(
            &self.bin,
            &["--size", "1280x800"],
            &env,
            Some(&format!("{}\n{extra_config}\n", self.config)),
        )?);

        Ok(())
    }

    fn session(&self) -> Result<&Session> {
        self.session.as_ref().ok_or_else(|| "no session".into())
    }

    /// Forgets the cache and the session: the next run is cold.
    fn reset(&mut self) -> Result<()> {
        self.session = None;
        let _ = fs::remove_dir_all(&self.cache);
        fs::create_dir_all(&self.cache).map_err(|error| error.to_string())
    }

    /// One launch. `cold` starts from an empty XDG cache and a fresh session, with the page
    /// cache dropped where the kernel allows; a warm launch reuses the cache and session.
    pub(super) fn run(&mut self, app: &App, cold: bool) -> Result<Run> {
        self.runs += 1;

        if cold {
            self.reset()?;
            drop_caches();
        }

        if app.name == PANEL || app.name == "wallpaper" {
            return self.boot(app);
        }

        if self.session.is_none() {
            self.start("")?;
        }

        self.client(app)
    }

    /// Compositor spawn to the first frame of an app the compositor starts itself.
    fn boot(&mut self, app: &App) -> Result<Run> {
        self.session = None;
        let spawned_ns = clock_ns()? as u64;

        self.start(if app.name == PANEL { "panel = on" } else { "" })?;
        let session = self.session()?;
        let wm = wait_applied(session, &wm::binary(app.binary), app.name)?;

        Ok(Run {
            wall_ms: wm.applied.saturating_sub(spawned_ns) as f64 / 1e6,
            cpu_ms: process_cpu_time(session.wm_pid).unwrap_or(0) as f64 / 1e6,
            ..Run::default()
        })
    }

    fn client(&mut self, app: &App) -> Result<Run> {
        let marks = self.cache.join(format!("marks-{}-{}", app.name, self.runs));
        let scratch = self.cache.clone();
        let picture = picture().display().to_string();
        let args: Vec<String> = app
            .args
            .iter()
            .map(|a| a.replace("{picture}", &picture))
            .collect();
        let extra = [(
            "STILRA_STARTUP_MARKS".to_owned(),
            marks.display().to_string(),
        )];
        let session = self.session.as_mut().ok_or("no session")?;

        let spawned_ns = clock_ns()? as u64;
        let proc = session.spawn(&self.bin.join(app.binary), &args, &extra, QUIET)?;
        let counted = counter(proc.pid, &scratch);
        let session = self.session()?;

        let wm = wait_applied(session, &wm::pid(proc.pid), app.name)?;
        let seen_ns = clock_ns()? as u64;
        let mapped_ns = wm.applied.min(seen_ns);
        let wall_ms = mapped_ns.saturating_sub(spawned_ns) as f64 / 1e6;
        let mut settle = Vec::new();
        let spent_ns = process_cpu_time(proc.pid).unwrap_or(0);
        let cpu_ms = spent_ns as f64 / 1e6;
        let instructions = counted.and_then(Counter::finish);

        if self.settle {
            let session = self.session()?;
            scene::wait_for(session, app.role, Duration::from_secs(20), |s| {
                s.visible.contains_key(app.role)
            })?;
            let seen = clock_ns()? as u64;
            let second = phase::marks(&marks)
                .iter()
                .find(|mark| mark.name == "second-commit")
                .map(|mark| mark.mono_ns);
            let after = wm::read(&session.path.join("wm-marks"), &wm::pid(proc.pid)).unwrap_or(wm);
            settle = wm::settle(&after, second, seen);
        }
        let found = phase::marks(&marks);
        let phases = phase::split(spawned_ns, mapped_ns, spent_ns, &found);

        kill_group(proc.pid)?;
        // The next launch must find the compositor idle again.
        scene::wait(self.session()?, app.role, |s| {
            !s.visible.contains_key(app.role)
        })?;

        Ok(Run {
            wall_ms,
            cpu_ms,
            instructions,
            settle,
            phases,
        })
    }
}
