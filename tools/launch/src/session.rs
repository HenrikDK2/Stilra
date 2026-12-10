//! `stilra-dev session`: operate one private headless wm (port of `scripts/dev/session`).
//!
//! Without pidfds the process is identified by pid plus its /proc start token, checked before
//! every signal. `WM_SESSION_DIR` selects another session.

use crate::common::{Result, json::Json, shlex};
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

struct Session {
    target: PathBuf,
    root: PathBuf,
    state: PathBuf,
    env: Vec<(String, String)>,
}

fn start_token(pid: u32) -> Result<String> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).map_err(|e| e.to_string())?;
    let tail = stat.rsplit_once(')').ok_or("bad /proc stat")?.1;

    tail.split_whitespace()
        .nth(19)
        .map(String::from)
        .ok_or_else(|| "bad /proc stat".into())
}

/// Whether the process is gone (or a zombie nobody has reaped yet).
fn exited(pid: u32, token: &str) -> bool {
    let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return true;
    };

    let tail = stat.rsplit_once(')').map_or("", |s| s.1);

    tail.split_whitespace().next() == Some("Z") || start_token(pid).as_deref() != Ok(token)
}

fn signal(pid: u32, name: &str) {
    let _ = Command::new("kill")
        .arg(format!("-{name}"))
        .arg(pid.to_string())
        .status();
}

fn wait_exit(pid: u32, token: &str, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;

    while !exited(pid, token) {
        if Instant::now() > deadline {
            return false;
        }

        std::thread::sleep(Duration::from_millis(10));
    }

    true
}

impl Session {
    fn new() -> Result<Session> {
        let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
        let target =
            std::env::var_os("CARGO_TARGET_DIR").map_or(cwd.join(".target"), PathBuf::from);
        let target = fs::canonicalize(&target).unwrap_or(target);
        let root =
            std::env::var_os("WM_SESSION_DIR").map_or(target.join("wm-session"), PathBuf::from);
        let mut made = fs::DirBuilder::new();
        made.recursive(true)
            .mode(0o700)
            .create(&root)
            .map_err(|e| e.to_string())?;
        let root = fs::canonicalize(&root).map_err(|e| e.to_string())?;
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
            ("WM_TEST_COMPANIONS".into(), "off".into()),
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

    /// The recorded wm process; an error when it is gone or the pid was reused.
    fn process(&self) -> Result<(u32, String)> {
        let text =
            fs::read_to_string(&self.state).map_err(|e| format!("session unavailable: {e}"))?;
        let json = Json::parse(&text)?;
        let pid = json
            .items()
            .first()
            .and_then(Json::as_f64)
            .ok_or("bad process.json")? as u32;
        let token = json
            .items()
            .get(1)
            .and_then(Json::as_str)
            .ok_or("bad process.json")?;

        if exited(pid, token) {
            return Err("session unavailable: session process has exited".into());
        }

        Ok((pid, token.into()))
    }

    fn start(&self, rest: &[String]) -> Result<()> {
        if self.state.exists() {
            if self.process().is_ok() {
                return Err("session already running".into());
            }

            let _ = fs::remove_file(&self.state);
        }

        let log = File::create(self.root.join("stderr")).map_err(|e| e.to_string())?;
        let profile = std::env::var("STILRA_BENCH_PROFILE").unwrap_or_else(|_| "bench-fast".into());
        let mut child: Child = self
            .command(self.target.join(profile).join("wm"))
            .args(["--backend", "headless"])
            .args(rest)
            .args(["--socket", "wm-session", "--dump"])
            .arg(self.root.join("frame.ppm"))
            .arg("--trace")
            .arg(self.root.join("trace"))
            .stdout(Stdio::piped())
            .stderr(log)
            .stdin(Stdio::null())
            .process_group(0)
            .spawn()
            .map_err(|e| format!("wm: {e}"))?;
        let mut line = String::new();
        let stdout = child.stdout.take().ok_or("no wm stdout")?;
        let _ = BufReader::new(stdout).read_line(&mut line);

        if line.trim() != "wm-session" {
            let _ = child.wait();

            return Err(fs::read_to_string(self.root.join("stderr")).unwrap_or_default());
        }

        let pid = child.id();
        let token = start_token(pid)?;
        fs::write(&self.state, format!("[{pid}, \"{token}\"]")).map_err(|e| e.to_string())?;
        println!(
            "XDG_RUNTIME_DIR={} WAYLAND_DISPLAY=wm-session",
            shlex::quote(&self.root.display().to_string())
        );
        println!("just session launch foot");

        Ok(())
    }

    fn stop(&self) -> Result<()> {
        let (pid, token) = self.process()?;
        signal(pid, "TERM");

        if !wait_exit(pid, &token, Duration::from_secs(5)) {
            signal(pid, "KILL");

            if !wait_exit(pid, &token, Duration::from_secs(5)) {
                return Err("session failed to exit".into());
            }
        }

        let _ = fs::remove_file(&self.state);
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
        signal(pid, "USR1");

        // The compositor renames a finished PPM into place: a new file identity is the frame.
        while identity(&ppm).is_none() || identity(&ppm) == before {
            if Instant::now() > deadline || exited(pid, &token) {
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

    fn run_command(&self, rest: &[String]) -> Result<u8> {
        self.start(&[])?;
        let result = self.run_started(rest);
        let stopped = self.stop();

        result.and_then(|code| stopped.map(|()| code))
    }

    fn run_started(&self, rest: &[String]) -> Result<u8> {
        let sampler = if self.profiling() {
            let (pid, _) = self.process()?;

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
            signal(sampler.id(), "TERM");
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

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;

    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|c| c.is_file())
}

fn dispatch(session: &Session, args: &[String]) -> Result<u8> {
    let (cmd, rest) = args
        .split_first()
        .map_or(("start", &[][..]), |(c, r)| (c.as_str(), r));

    match cmd {
        "run" if !rest.is_empty() => return session.run_command(rest),
        "start" => session.start(rest)?,
        "launch" if !rest.is_empty() => {
            session.process()?;
            let error = session.command(&rest[0]).args(&rest[1..]).exec();

            return Err(format!("{}: {error}", rest[0]));
        }
        "stop" => session.stop()?,
        "dump" => session.dump()?,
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
    let outcome = Session::new().and_then(|session| {
        let lock = File::options()
            .create(true)
            .append(true)
            .open(session.root.join("control.lock"));
        let lock = lock.map_err(|e| e.to_string())?;
        lock.lock().map_err(|e| e.to_string())?;

        dispatch(&session, args)
    });

    match outcome {
        Ok(code) => ExitCode::from(code),
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
