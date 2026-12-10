//! Private headless compositor session of the stage-2 suite (port of bench_session.py).

use super::Ctx;
use super::launch::{
    Io, LOG_TAIL_CHARS, Opts, SOCKET, compositor_arguments, private_environment, spawn_in,
    write_terminal_launcher,
};

use super::lines::Kid;
use super::resources::Edge;
use crate::common::Result;
use std::ffi::OsStr;
use std::fs;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const WARMUP: usize = 4;
pub const WORKERS: usize = 2;

pub struct Session {
    pub path: PathBuf,
    pub wm: Kid,
    pub env: Vec<(String, String)>,
    pub bench: PathBuf,
    pub startup_ns: u64,
    pub started_ns: i64,
    keyboard: Option<Kid>,
    wallpaper: Option<Kid>,
    pids: Vec<u32>,
    pub timeout: Duration,
}

impl Session {
    pub fn start(ctx: &mut Ctx, opts: Opts) -> Result<Session> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let path = std::env::temp_dir().join(format!(
            "wm-bench-{}-{}",
            std::process::id(),
            stamp.as_nanos()
        ));
        fs::create_dir_all(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut env = private_environment(ctx, &path);

        if let Some(cache) = &ctx.cache {
            env.retain(|(k, _)| k != "XDG_CACHE_HOME");
            env.push(("XDG_CACHE_HOME".into(), cache.display().to_string()));
        }

        let seed = ctx
            .var("WM_BENCH_SEED")
            .and_then(|s| s.parse().ok())
            .unwrap_or(17);
        let blank = ctx.var("WM_BENCH_LAUNCH") == Some("synthetic-blank");
        let terminal = write_terminal_launcher(&path, seed, blank)?;
        let wm_path = ctx
            .var("WM_BENCH_WM")
            .map_or_else(|| ctx.exe.with_file_name("wm"), PathBuf::from);
        let args = compositor_arguments(ctx, &path, &terminal, opts);
        let begin = Instant::now();
        let started_ns = super::trace::clock_ns()?;
        let to_log = if opts.messages { Io::Merge } else { Io::Log };
        let wm = spawn_in(
            &path,
            &env,
            &wm_path,
            &args,
            &[],
            [Io::Null, Io::Pipe, to_log],
        )?;
        let mut session = Session {
            path: path.clone(),
            env,
            bench: ctx.exe.clone(),
            startup_ns: 0,
            started_ns,
            keyboard: None,
            wallpaper: None,
            pids: vec![wm.pid()],
            wm,
            timeout: ctx.timeout,
        };

        session.wm.receive(Some(SOCKET), ctx.timeout)?;
        let socket = path.join(SOCKET);
        UnixStream::connect(&socket).map_err(|e| format!("{}: {e}", socket.display()))?;
        session.startup_ns = begin.elapsed().as_nanos() as u64;

        if let Some(seen) = &mut ctx.renderers {
            let logged = super::renderer_log::wait_logged(&path.join("log"));
            seen.push((super::renderer_log::flag_of(&session.wm.name), logged));
        }

        let wallpaper = if opts.wallpaper && ctx.var("WM_BENCH_WALLPAPER") != Some("synthetic-none")
        {
            Some(session.start_wallpaper(ctx)?)
        } else {
            None
        };
        let bench = ctx.exe.clone();
        let keyboard = session.spawn(&bench, &["stream"], &[], [Io::Pipe, Io::Pipe, Io::Log])?;

        if let Some(mut layer) = wallpaper {
            session.wait_layer(&mut layer)?;
            session.wallpaper = Some(layer);
        }

        keyboard.receive(Some("ready"), ctx.timeout)?;
        session.keyboard = Some(keyboard);
        ctx.observe(session.wm.pid(), Edge::Start)?;

        Ok(session)
    }

    pub fn start_wallpaper(&mut self, ctx: &Ctx) -> Result<Kid> {
        let image = super::wallpaper::image(ctx, &self.path)?;
        let program = ctx.exe.with_file_name("wallpaper");
        let args = vec!["-i".to_owned(), image.display().to_string()];
        let env = [("WAYLAND_DEBUG".to_owned(), "client".to_owned())];

        self.spawn(&program, &args, &env, [Io::Null, Io::Log, Io::Pipe])
    }

    pub fn wait_layer(&self, kid: &mut Kid) -> Result<()> {
        let err = kid.err.as_ref().ok_or("wallpaper stderr")?;

        loop {
            let line = err
                .next(self.timeout, "wallpaper to enter the output")
                .map_err(|e| format!("{} exited before entering the output ({e})", kid.name))?;

            if line.contains("wl_surface") && line.contains(".enter") {
                return Ok(());
            }
        }
    }

    /// Spawn a child in its own process group; the session kills it when it ends.
    pub fn spawn(
        &mut self,
        program: &Path,
        args: &[impl AsRef<OsStr>],
        extra_env: &[(String, String)],
        io: [Io; 3],
    ) -> Result<Kid> {
        let kid = spawn_in(&self.path, &self.env, program, args, extra_env, io)?;
        self.pids.push(kid.pid());

        Ok(kid)
    }

    /// Start the busy CPU workers that load the machine.
    pub fn workers(&mut self) -> Result<Vec<u32>> {
        let bench = self.bench.clone();
        let mut pids = Vec::new();

        for _ in 0..WORKERS {
            let worker = self.spawn(&bench, &["busy"], &[], [Io::Null, Io::Log, Io::Log])?;
            pids.push(worker.pid());
        }

        Ok(pids)
    }

    /// Pid of the key-injection stream child.
    pub fn keyboard_pid(&self) -> Option<u32> {
        self.keyboard.as_ref().map(Kid::pid)
    }

    /// Inject a key combo; return the injection timestamp in nanoseconds.
    pub fn send(&mut self, key: &str) -> Result<i64> {
        let timeout = self.timeout;
        let keyboard = self.keyboard.as_mut().ok_or("no keyboard stream")?;
        keyboard.write(&format!("{key}\n"))?;
        let line = keyboard.receive(None, timeout)?;

        line.parse()
            .map_err(|_| format!("keyboard stream: {line:?}"))
    }

    /// Quit the compositor through its keybinding and require a clean exit.
    pub fn finish(&mut self, ctx: &mut Ctx) -> Result<Vec<TraceEvent>> {
        ctx.observe(self.wm.pid(), Edge::End)?;
        self.send("Super+Shift+E")?;
        let end = Instant::now() + self.timeout;

        loop {
            if let Some(status) = self.wm.child.try_wait().map_err(|e| e.to_string())? {
                if !status.success() {
                    return Err("wm exited unsuccessfully".into());
                }

                break;
            }

            if Instant::now() > end {
                return Err("wm did not exit".into());
            }

            std::thread::sleep(Duration::from_millis(1));
        }

        // Sessions started without tracing leave no trace file.
        let trace = fs::read_to_string(self.path.join("trace")).unwrap_or_default();

        Ok(trace.lines().filter_map(TraceEvent::parse).collect())
    }

    /// Tail of the session log, attached to errors.
    pub fn log_tail(&self) -> String {
        let text = fs::read_to_string(self.path.join("log")).unwrap_or_default();
        let skip = text.chars().count().saturating_sub(LOG_TAIL_CHARS);

        text.chars().skip(skip).collect()
    }
}

#[derive(Clone)]
pub struct TraceEvent {
    pub stamp: i64,
    pub name: String,
    pub arg: String,
}

impl TraceEvent {
    fn parse(line: &str) -> Option<TraceEvent> {
        let mut parts = line.splitn(3, char::is_whitespace);
        let stamp = parts.next()?.parse().ok()?;
        let name = parts.next()?.to_owned();
        let arg = parts.next().unwrap_or("").to_owned();

        Some(TraceEvent { stamp, name, arg })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        for pid in &self.pids {
            let _ = Command::new("kill")
                .args(["-KILL", "--", &format!("-{pid}")])
                .stderr(Stdio::null())
                .status();
        }

        let _ = self.wm.child.wait();
        let _ = fs::remove_dir_all(&self.path);
    }
}
