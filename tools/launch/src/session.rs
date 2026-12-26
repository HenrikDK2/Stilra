//! `stilra-launch session`: operate one private headless wm (port of `tools/scripts/dev/session`).
//!
//! Without pidfds the process is identified by pid plus its /proc start token, checked before
//! every signal. `WM_SESSION_DIR` selects another session.

mod process;
mod publication;
mod readiness;

use crate::common::process::which;
use process::{exited, send_signal, signal, start_token, wait_exit};

use crate::common::{Result, json::Json, shlex};
use std::fs::{self, File};
use std::io::ErrorKind;
use std::os::fd::OwnedFd;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);

struct Session {
    target: PathBuf,
    root: PathBuf,
    state: PathBuf,
    env: Vec<(String, String)>,
}

impl Session {
    fn new() -> Result<Session> {
        let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
        let target =
            std::env::var_os("CARGO_TARGET_DIR").map_or(cwd.join(".target"), PathBuf::from);
        let target = fs::canonicalize(&target).unwrap_or(target);
        let root =
            std::env::var_os("WM_SESSION_DIR").map_or(target.join("wm-session"), PathBuf::from);
        let root = crate::session_runtime::prepare(&root)?;
        let path = |name: &str| root.join(name).display().to_string();
        // WM_PORTAL="": a private session never starts wm-portal on the user's bus.
        let env = vec![
            ("HOME".into(), path("home")),
            ("XDG_RUNTIME_DIR".into(), root.display().to_string()),
            ("XDG_CONFIG_HOME".into(), path("config")),
            ("XDG_CACHE_HOME".into(), path("cache")),
            ("XDG_DATA_HOME".into(), path("data")),
            ("XDG_STATE_HOME".into(), path("state")),
            ("WAYLAND_DISPLAY".into(), "wm-session".into()),
            ("WM_PORTAL".into(), String::new()),
            ("WM_TEST_SHARE_DIRECT".into(), "allow".into()),
        ];

        Ok(Session {
            target,
            state: root.join("process.json"),
            root,
            env,
        })
    }

    fn command(&self, program: impl AsRef<std::ffi::OsStr>) -> Command {
        let mut command = Command::new(program);

        for key in ["WAYLAND_SOCKET", "DISPLAY", "STILRA_LOG_DIR"] {
            command.env_remove(key);
        }

        command.envs(self.env.iter().map(|(k, v)| (k, v)));

        command
    }

    fn profiling(&self) -> bool {
        std::env::var_os("WM_PROFILE").is_some()
    }

    fn profile_bin(&self) -> Result<PathBuf> {
        if let Some(given) = std::env::var_os("STILRA_PROFILE_BIN") {
            return Ok(given.into());
        }

        let built = ["bench-fast", "release", "debug"]
            .map(|name| self.target.join(name).join("stilra-profile"));
        let time = |path: &PathBuf| fs::metadata(path).and_then(|m| m.modified()).ok();

        built
            .into_iter()
            .filter(|path| path.is_file())
            .max_by_key(time)
            .ok_or_else(|| {
                concat!(
                    "stilra-profile is not built: ",
                    "cargo build -p stilra-profile or set STILRA_PROFILE_BIN"
                )
                .into()
            })
    }

    /// The recorded wm process. Invalid state cannot authorize a signal or a fresh start.
    fn owner(&self) -> Result<Option<(u32, String)>> {
        let text = match fs::read_to_string(&self.state) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("session state {}: {error}", self.state.display())),
        };
        let json = Json::parse(&text)?;
        let [pid, token] = json.items() else {
            return Err("bad process.json".into());
        };

        let pid = pid
            .as_f64()
            .filter(|n| n.fract() == 0.0 && *n > 0.0 && *n <= f64::from(i32::MAX))
            .ok_or("bad process.json pid")? as u32;
        let token = token
            .as_str()
            .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            .ok_or("bad process.json start token")?;

        if exited(pid, token)? {
            return Ok(None);
        }
        Ok(Some((pid, token.into())))
    }

    fn process(&self) -> Result<(u32, String)> {
        self.owner()?
            .ok_or_else(|| "session unavailable: no live session process".into())
    }

    fn start(&self, rest: &[String]) -> Result<(u32, String)> {
        let owner = self.owner().map_err(|error| {
            format!(
                "remove stale session state {}: {error}",
                self.state.display()
            )
        })?;
        if owner.is_some() {
            return Err("session already running".into());
        }

        crate::session_runtime::write_standard_config(&self.root)?;
        let log = File::create(self.root.join("stderr")).map_err(|e| e.to_string())?;
        let profile = std::env::var("STILRA_BENCH_PROFILE").unwrap_or_else(|_| "bench-fast".into());
        let (reader, writer) =
            UnixStream::pair().map_err(|error| format!("wm readiness: {error}"))?;
        let mut child: Child = self
            .command(self.target.join(profile).join("stilra-wm"))
            .args(["--backend", "headless"])
            .args(rest)
            .args(["--socket", "wm-session", "--dump"])
            .arg(self.root.join("frame.ppm"))
            .arg("--trace")
            .arg(self.root.join("trace"))
            .stdout(Stdio::from(OwnedFd::from(writer)))
            .stderr(log)
            .stdin(Stdio::null())
            .process_group(0)
            .spawn()
            .map_err(|e| format!("wm: {e}"))?;
        if let Err(error) = readiness::ready(reader, Instant::now() + STARTUP_TIMEOUT) {
            let error = publication::with_cleanup(&mut child, error);
            return match fs::read_to_string(self.root.join("stderr")) {
                Ok(log) if !log.trim().is_empty() => Err(format!("{error}\n{log}")),
                Ok(_) => Err(error),
                Err(read) => Err(format!("{error}\nread session stderr: {read}")),
            };
        }

        let owner = publication::publish(&mut child, &self.state)?;
        println!(
            "XDG_RUNTIME_DIR={} WAYLAND_DISPLAY=wm-session",
            shlex::quote(&self.root.display().to_string())
        );
        println!("just session launch foot");

        Ok(owner)
    }

    fn stop(&self, expected: Option<(u32, String)>) -> Result<()> {
        if expected.is_some() && !self.state.try_exists().map_err(|error| error.to_string())? {
            return Ok(());
        }
        let current = self.process()?;
        if expected.is_some_and(|owner| owner != current) {
            return Ok(());
        }
        let (pid, token) = current;
        signal(pid, &token, "TERM")?;

        if !wait_exit(pid, &token, Duration::from_secs(5))? {
            signal(pid, &token, "KILL")?;

            if !wait_exit(pid, &token, Duration::from_secs(5))? {
                return Err("session failed to exit".into());
            }
        }

        fs::remove_file(&self.state).map_err(|e| format!("{}: {e}", self.state.display()))?;
        println!("{}", self.root.join("trace").display());

        Ok(())
    }

    fn dump(&self) -> Result<()> {
        let ppm = self.root.join("frame.ppm");
        let (pid, token) = self.process()?;
        let identity = |path: &Path| {
            fs::metadata(path)
                .map(|m| (m.ino(), m.mtime(), m.mtime_nsec(), m.len()))
                .ok()
        };

        let before = identity(&ppm);
        let deadline = Instant::now() + Duration::from_secs(10);
        if !signal(pid, &token, "USR1")? {
            return Err("session process exited before the frame request".into());
        }

        // The compositor renames a finished PPM into place: a new file identity is the frame.
        while identity(&ppm).is_none() || identity(&ppm) == before {
            if Instant::now() > deadline || exited(pid, &token)? {
                return Err("session unavailable: no frame dumped".into());
            }

            std::thread::sleep(Duration::from_millis(5));
        }

        let converter = ["magick", "convert"].iter().find_map(|name| which(name));

        match converter {
            Some(convert) => {
                let png = ppm.with_extension("png");
                let ok = Command::new(convert)
                    .arg(&ppm)
                    .arg(&png)
                    .status()
                    .is_ok_and(|s| s.success());

                if !ok {
                    return Err("image conversion failed".into());
                }

                println!("{}", png.display());
            }
            None => println!("{}", ppm.display()),
        }

        Ok(())
    }

    /// Hold the named advisory lock until the returned file is dropped.
    fn lock(&self, name: &str) -> Result<File> {
        let lock = File::options()
            .create(true)
            .append(true)
            .open(self.root.join(name))
            .map_err(|e| e.to_string())?;
        lock.lock().map_err(|e| e.to_string())?;

        Ok(lock)
    }

    /// The control lock covers only starting and stopping the compositor. It is released while
    /// the command runs, so `session dump` and `launch` from inside the command cannot deadlock.
    fn run_command(&self, rest: &[String]) -> Result<u8> {
        let owner = self
            .lock("control.lock")
            .and_then(|_lock| self.start(&[]))?;
        let result = self.run_started(rest, owner.0);
        let stopped = self
            .lock("control.lock")
            .and_then(|_lock| self.stop(Some(owner)));

        result.and_then(|code| stopped.map(|()| code))
    }

    fn run_started(&self, rest: &[String], pid: u32) -> Result<u8> {
        let sampler = if self.profiling() {
            Some(
                self.command(self.profile_bin()?)
                    .args(["sandbox", "--pid", &pid.to_string()])
                    .spawn()
                    .map_err(|e| e.to_string())?,
            )
        } else {
            None
        };
        let status = self.command(&rest[0]).args(&rest[1..]).status();

        if let Some(mut sampler) = sampler {
            // `stilra-profile sandbox` writes its capture directory on SIGTERM.
            if let Err(error) = send_signal(sampler.id(), "TERM") {
                eprintln!("{error}");
            }

            let deadline = Instant::now() + Duration::from_secs(30);

            while sampler.try_wait().ok().flatten().is_none() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }

            let _ = sampler.kill();
            let _ = sampler.wait();
        }

        let status = status.map_err(|e| format!("{}: {e}", rest[0]))?;

        Ok(status
            .code()
            .map_or_else(|| 128 + status.signal().unwrap_or(0) as u8, |c| c as u8))
    }
}

fn dispatch(session: &Session, args: &[String]) -> Result<u8> {
    let (cmd, rest) = args
        .split_first()
        .map_or(("start", &[][..]), |(c, r)| (c.as_str(), r));

    match cmd {
        "run" if !rest.is_empty() => return session.run_command(rest),
        "start" => {
            let _lock = session.lock("control.lock")?;
            session.start(rest)?;
        }
        "launch" if !rest.is_empty() => {
            session.process()?;
            let error = session.command(&rest[0]).args(&rest[1..]).exec();

            return Err(format!("{}: {error}", rest[0]));
        }
        "stop" => {
            let _lock = session.lock("control.lock")?;
            session.stop(None)?
        }
        // Dumps serialize among themselves but never wait on the control lock.
        "dump" => {
            let _lock = session.lock("dump.lock")?;
            session.dump()?
        }
        _ => {
            return Err(concat!(
                "usage: just session ",
                "[run command ... | start [wm options] | launch command ... | stop | dump]"
            )
            .into());
        }
    }

    Ok(0)
}

pub fn run(args: &[String]) -> ExitCode {
    let outcome = Session::new().and_then(|session| dispatch(&session, args));

    match outcome {
        Ok(code) => ExitCode::from(code),
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
