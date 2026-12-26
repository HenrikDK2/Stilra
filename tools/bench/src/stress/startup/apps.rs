//! The apps measured and the compositor lane each one launches in.

use super::{Duration, Instant, Path, PathBuf, Result, Session};
use super::{
    phase,
    sample::{Run, counter, drop_caches},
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

        let measured = if app.name == PANEL || app.name == "wallpaper" {
            self.boot(app)
        } else {
            if self.session.is_none() {
                self.start("")?;
            }
            self.client(app)
        };

        if measured.is_err() {
            self.session = None;
        }
        measured
    }

    /// Compositor spawn to the first frame of an app the compositor starts itself.
    fn boot(&mut self, app: &App) -> Result<Run> {
        self.session = None;
        let spawned_ns = now_ns()?;

        self.start(if app.name == PANEL { "panel = on" } else { "" })?;
        let session = self.session()?;
        let wm = wait_applied(session, &wm::binary(app.binary), app.name)?;

        let cpu = process_cpu_time(session.wm_pid).ok();
        let observed_ns = now_ns()?;
        Ok(Run {
            wall_ms: applied_ms(spawned_ns, wm.applied, observed_ns)?,
            wm_cpu_ms: cpu.map(|ns| ns as f64 / 1e6),
            cpu_observation_delay_ms: observation_delay(wm.applied, observed_ns, cpu),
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

        let spawned_ns = now_ns()?;
        let proc = session.spawn(&self.bin.join(app.binary), &args, &extra, QUIET)?;
        let pid = proc.pid;
        drop(proc);
        finish_client(session, pid, app.role, |session| {
            let counted = counter(pid, &scratch)?;
            let wm = wait_applied(session, &wm::pid(pid), app.name)?;
            let spent_ns = process_cpu_time(pid).ok();
            let observed_ns = now_ns()?;
            let applied = wm.applied;
            let wall_ms = applied_ms(spawned_ns, applied, observed_ns)?;
            let instructions = counted
                .map(crate::stress::instructions::Counter::finish)
                .transpose()?;
            let mut settle = Vec::new();
            if self.settle {
                scene::wait_for(session, app.role, Duration::from_secs(20), |s| {
                    s.visible.contains_key(app.role)
                })?;
                let seen = now_ns()?;
                let second = phase::marks(&marks)
                    .iter()
                    .find(|mark| mark.name == "second-commit")
                    .map(|mark| mark.mono_ns);
                let after = wm::read(&session.path.join("wm-marks"), &wm::pid(pid)).unwrap_or(wm);
                settle = wm::settle(&after, second, seen);
            }

            let phases = phase::split(spawned_ns, applied, spent_ns, &phase::marks(&marks));
            Ok(Run {
                wall_ms,
                cpu_ms: spent_ns.map(|ns| ns as f64 / 1e6),
                cpu_observation_delay_ms: observation_delay(applied, observed_ns, spent_ns),
                instructions,
                settle,
                phases,
                ..Run::default()
            })
        })
    }
}

fn finish_client(
    session: &mut Session,
    pid: u32,
    role: &str,
    measure: impl FnOnce(&Session) -> Result<Run>,
) -> Result<Run> {
    let measured = measure(session);
    let stopped = session.terminate_client(pid, Duration::from_secs(5));
    match (measured, stopped) {
        (Ok(run), Ok(())) => {
            scene::wait(session, role, |scene| !scene.visible.contains_key(role))?;
            Ok(run)
        }
        (Ok(_), Err(error)) | (Err(error), Ok(())) => Err(error),
        (Err(measurement), Err(cleanup)) => {
            Err(format!("{measurement}; startup cleanup: {cleanup}"))
        }
    }
}

fn now_ns() -> Result<u64> {
    u64::try_from(clock_ns()?).map_err(|error| error.to_string())
}

fn applied_ms(spawned: u64, applied: u64, observed: u64) -> Result<f64> {
    if applied > observed {
        return Err("applied commit timestamp follows its observation".into());
    }

    applied
        .checked_sub(spawned)
        .map(|elapsed| elapsed as f64 / 1e6)
        .ok_or_else(|| "applied commit timestamp precedes launch".into())
}

fn observation_delay(applied: u64, observed: u64, cpu: Option<u64>) -> Option<f64> {
    cpu.and_then(|_| observed.checked_sub(applied))
        .map(|delay| delay as f64 / 1e6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_startup_measurement_reaps_the_client() {
        let scratch = stilra_tool_common::testing::TempDir::new("bench-failed-launch");
        let executable = std::env::current_exe().unwrap();
        let wm = executable
            .ancestors()
            .skip(1)
            .map(|dir| dir.join("bench-fixture-session-wm"))
            .find(|path| path.is_file())
            .expect("fixture compositor binary");
        let mut session = Session::start_with(
            scratch.path(),
            &wm,
            &[],
            &[("STILRA_BENCH_TEST_WM_MODE", Some("ready"))],
            None,
        )
        .unwrap();
        let client = session
            .spawn(Path::new("sh"), &["-c", "exec sleep 30"], &[], QUIET)
            .unwrap();
        let pid = client.pid;
        drop(client);

        let result = finish_client(&mut session, pid, "test", |session| {
            assert!(session.client_alive(pid).unwrap());
            Err("injected observation failure".into())
        });
        assert_eq!(
            result.err().as_deref(),
            Some("injected observation failure")
        );
        assert!(session.client_alive(pid).unwrap_err().contains("not owned"));
    }

    #[test]
    fn startup_clock_boundaries_are_validated_without_replacing_unknown_cpu() {
        assert_eq!(applied_ms(1_000_000, 2_000_000, 3_000_000), Ok(1.0));
        assert!(applied_ms(2, 1, 3).is_err());
        assert!(applied_ms(1, 3, 2).is_err());
        assert_eq!(observation_delay(1_000_000, 2_000_000, Some(0)), Some(1.0));
        assert_eq!(observation_delay(1_000_000, 2_000_000, None), None);
    }
}
