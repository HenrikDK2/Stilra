//! How the stage-2 session starts its processes: environment, terminal launcher, arguments.

use super::Ctx;
use super::lines::{Kid, Lines};
use super::pyrandom::PyRandom;
use crate::common::Result;
use crate::slot;
use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const SOCKET: &str = "wm-bench";
const DROPPED: [&str; 7] = [
    "WAYLAND_SOCKET",
    "DISPLAY",
    "SWAYSOCK",
    "TERM",
    "WM_TERMINAL",
    "WAYLAND_DEBUG",
    "STILRA_LOG_DIR",
];
const MIN_TRACE_EVENTS: usize = 1 << 18;
const TRACE_EVENTS_PER_ITERATION: usize = 64;
pub const LOG_TAIL_CHARS: usize = 2000;

#[derive(Clone, Copy)]
pub struct Opts {
    pub trace: usize,
    pub messages: bool,
    pub hdr: bool,
    pub wallpaper: bool,
}

impl Opts {
    pub fn new(trace: usize) -> Self {
        Opts {
            trace,
            messages: false,
            hdr: false,
            wallpaper: true,
        }
    }
}

/// How a spawned child's standard streams are wired.
#[derive(Clone, Copy, PartialEq)]
pub enum Io {
    Log,
    Pipe,
    Null,
    /// Standard error shares the standard-output pipe (only valid as the third stream).
    Merge,
}

pub fn private_environment(ctx: &Ctx, path: &Path) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = std::env::vars().collect();
    env.retain(|(k, _)| !DROPPED.contains(&k.as_str()) && !k.starts_with("WM_BENCH_"));
    let p = path.display().to_string();

    let idle = if ctx.var("WM_BENCH_IDLE_STAGES").is_some() {
        "on"
    } else {
        "off"
    };
    let mut set = vec![
        ("HOME", p.clone()),
        ("WM_BENCH_SIZE", ctx.size.clone()),
        ("XDG_RUNTIME_DIR", p.clone()),
        ("WAYLAND_DISPLAY", SOCKET.to_owned()),
        ("SHELL", "/bin/sh".to_owned()),
        // Never start wm-portal: it would claim its name on the user's bus.
        ("WM_PORTAL", String::new()),
        ("WM_TEST_COMPANIONS", "off".to_owned()),
        ("WM_TEST_SHARE_DIRECT", "allow".to_owned()),
        ("WM_TEST_VIRTUAL_INPUT", ctx.exe.display().to_string()),
        // Latency rows time one input to one frame; animations add frames of their own.
        ("WM_TEST_ANIMATIONS", "off".to_owned()),
        ("WM_TEST_IDLE", idle.to_owned()),
    ];

    for name in [
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
    ] {
        set.push((name, format!("{p}/{name}")));
    }

    for (name, value) in set {
        env.retain(|(k, _)| k != name);
        env.push((name.to_owned(), value));
    }

    env.extend(ctx.vars.iter().map(|(k, v)| (k.clone(), v.clone())));

    env
}

/// The terminal wrapper script and the corpus it prints (the Python harness's corpus for the seed).
pub fn write_terminal_launcher(path: &Path, seed: u32, blank: bool) -> Result<PathBuf> {
    const WORDS: &str =
        "build cache target frame output dispatch layout client image compose duration";
    let words: Vec<&str> = WORDS.split(' ').collect();
    let mut rng = PyRandom::new(seed);
    let mut text = String::new();

    for index in 0..256 {
        let count = rng.range(3, 12);
        let message: Vec<&str> = (0..count).map(|_| *rng.choice(&words)).collect();
        let micros = rng.range(0, 1000);
        text.push_str(&format!("{index:04}  {}  {micros} us\n", message.join(" ")));
    }

    let corpus = path.join("terminal-output");
    fs::write(&corpus, text).map_err(|e| e.to_string())?;

    let command = if blank {
        "cat".to_owned()
    } else {
        format!("cat '{}' -", corpus.display())
    };
    let terminal = path.join("terminal");
    fs::write(
        &terminal,
        format!("#!/bin/sh\nexec foot -o cursor.blink=no {command}\n"),
    )
    .map_err(|e| e.to_string())?;
    fs::set_permissions(&terminal, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;

    Ok(terminal)
}

pub fn spawn_in(
    path: &Path,
    env: &[(String, String)],
    program: &Path,
    args: &[impl AsRef<OsStr>],
    extra_env: &[(String, String)],
    io: [Io; 3],
) -> Result<Kid> {
    let mut command = Command::new(program);
    command.args(args).process_group(0).env_clear();
    command.envs(env.iter().map(|(k, v)| (k, v)));
    command.envs(extra_env.iter().map(|(k, v)| (k, v)));
    slot::mark_child(&mut command);
    let log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path.join("log"))
        .map_err(|e| e.to_string())?;
    let merged = if io[2] == Io::Merge {
        Some(std::io::pipe().map_err(|e| e.to_string())?)
    } else {
        None
    };
    let wire = |io: Io| match io {
        Io::Merge => Err("merge is only valid for standard error".to_owned()),
        Io::Pipe => Ok(Stdio::piped()),
        Io::Null => Ok(Stdio::null()),
        Io::Log => log.try_clone().map(Stdio::from).map_err(|e| e.to_string()),
    };

    command.stdin(wire(io[0])?);

    match &merged {
        Some((_, writer)) => {
            command.stdout(writer.try_clone().map_err(|e| e.to_string())?);
            command.stderr(writer.try_clone().map_err(|e| e.to_string())?);
        }
        None => {
            command.stdout(wire(io[1])?).stderr(wire(io[2])?);
        }
    }

    let mut child = command
        .spawn()
        .map_err(|e| format!("{}: {e}", program.display()))?;
    let words: Vec<String> = args
        .iter()
        .map(|a| a.as_ref().to_string_lossy().into_owned())
        .collect();

    let out = match merged {
        Some((reader, writer)) => {
            drop(writer);
            Some(Lines::spawn(reader, child.id()))
        }
        None => child.stdout.take().map(|s| Lines::spawn(s, child.id())),
    };

    Ok(Kid {
        stdin: child.stdin.take(),
        out,
        err: child.stderr.take().map(|s| Lines::spawn(s, child.id())),
        child,
        name: format!("{} {}", program.display(), words.join(" ")),
    })
}

pub fn compositor_arguments(ctx: &Ctx, path: &Path, terminal: &Path, opts: Opts) -> Vec<String> {
    let mut args: Vec<String> = [
        "--backend",
        "headless",
        "--socket",
        SOCKET,
        "--size",
        &ctx.size,
        "--terminal",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    args.push(terminal.display().to_string());

    if let Some(renderer) = ctx.var("WM_BENCH_RENDERER") {
        args.extend(["--renderer".into(), renderer.into()]);
    }

    if opts.hdr {
        args.extend(["--hdr".into(), "on".into()]);
    }

    if let Some(fake) = ctx.var("WM_BENCH_KMS_FAKE").filter(|f| !f.is_empty()) {
        let profile = if fake == "clock" { "clock" } else { "default" };
        args.extend([
            "--planes".into(),
            "default".into(),
            "--kms-fake".into(),
            profile.into(),
        ]);

        if profile == "clock" {
            args.extend(["--refresh", "120", "--vrr", "off"].map(Into::into));
        }
    } else if let Some(planes) = ctx.var("WM_BENCH_PLANES").filter(|p| !p.is_empty()) {
        args.extend(["--planes".into(), planes.into()]);
    }

    if let Some(config) = ctx.var("WM_BENCH_CONFIG").filter(|c| !c.is_empty()) {
        args.extend(["--config".into(), config.into()]);
    }

    if opts.trace > 0 {
        let events = MIN_TRACE_EVENTS.max(opts.trace * TRACE_EVENTS_PER_ITERATION);
        args.extend([
            "--trace".into(),
            path.join("trace").display().to_string(),
            "--trace-events".into(),
            events.to_string(),
        ]);
    }

    args
}
