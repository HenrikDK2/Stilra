//! Fully private screen sharing stack for `share-real` (port of share_real_sandbox.py).
//!
//! One sandbox = private XDG_RUNTIME_DIR, dbus-daemon, pipewire, wireplumber (policy profile:
//! no ALSA, Bluetooth or camera monitors), headless wm with its wm-portal, and the stock
//! xdg-desktop-portal frontend configured through wm-portals.conf. Nothing reads the caller's
//! runtime dir, buses or PipeWire: the environment is rebuilt from a whitelist and checked
//! before every spawn. Dropping it kills every process group and removes the directory.

use super::environment::{self, bus_path};
use crate::capture::Capture;
use crate::client::Proc;
use crate::client::wait_line;
use crate::common::Result;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub const BACKEND: &str = "org.freedesktop.impl.portal.desktop.wm";
pub const DESKTOP: &str = "org.freedesktop.portal.Desktop";
const PORTAL_DATA: &str = "packages/wm/wm-portal/data";
const SOCKET: &str = "wm-real";
pub const TIMEOUT: Duration = Duration::from_secs(10);
const DIRECTORIES: [&str; 10] = [
    "run",
    "config",
    "state",
    "data",
    "cache",
    "config-dirs",
    "data-dirs",
    "portals",
    "services",
    "logs",
];

/// Where a spawned process writes: its log file, a pipe, or nowhere.
#[derive(Clone, Copy, PartialEq)]
pub enum Output {
    Log,
    Pipe,
    Null,
}

pub struct Sandbox {
    pub root: PathBuf,
    pub bin: PathBuf,
    pub env: Vec<(String, String)>,
    pub address: String,
    pub wm_pid: u32,
    children: Vec<Child>,
    capture: Option<Capture>,
}

impl Sandbox {
    /// Starts every daemon; `config` is wm config text, `renderer` software or vulkan.
    pub fn start(
        bin: &Path,
        size: &str,
        pick: &str,
        config: Option<&str>,
        renderer: &str,
    ) -> Result<Sandbox> {
        let root = make_root()?;
        let mut sandbox = Sandbox {
            env: environment::build(&root, pick)?,
            address: format!("unix:path={}/bus", root.display()),
            root,
            bin: bin.to_owned(),
            wm_pid: 0,
            children: Vec::new(),
            capture: None,
        };

        sandbox.layout(config)?;
        sandbox.start_bus()?;
        sandbox.start_pipewire()?;
        sandbox.spawn("wireplumber", &["wireplumber", "--profile", "policy"], &[])?;
        sandbox.start_wm(size, renderer)?;
        sandbox.start_frontend()?;

        if sandbox.env.iter().any(|(key, _)| key == "WM_PROFILE") {
            sandbox.start_capture()?;
        }

        Ok(sandbox)
    }

    fn layout(&self, config: Option<&str>) -> Result<()> {
        let root = &self.root;
        let error = |e: std::io::Error| e.to_string();

        for name in DIRECTORIES {
            fs::DirBuilder::new()
                .mode(0o700)
                .create(root.join(name))
                .map_err(error)?;
        }

        fs::write(root.join("bus.conf"), environment::bus_config(root)).map_err(error)?;

        if let Some(text) = config {
            fs::create_dir(root.join("config/stilra")).map_err(error)?;
            fs::write(root.join("config/stilra/config"), text).map_err(error)?;
        }

        // With XDG_DESKTOP_PORTAL_DIR set the frontend reads its config from there too.
        for name in ["wm.portal", "wm-portals.conf"] {
            let source = crate::common::repo::root().join(PORTAL_DATA).join(name);
            fs::copy(source, root.join("portals").join(name)).map_err(error)?;
        }

        // The frontend activates the permission store on demand.
        let store = environment::portal_libexec()?.join("xdg-permission-store");
        let service = format!(
            "[D-BUS Service]\nName=org.freedesktop.impl.portal.PermissionStore\nExec={}\n",
            store.display()
        );
        let path = root.join("services/org.freedesktop.impl.portal.PermissionStore.service");

        fs::write(path, service).map_err(error)
    }

    /// Starts `args` in its own process group with output in logs/<name>.log.
    pub fn spawn(&mut self, name: &str, args: &[&str], extra: &[(&str, String)]) -> Result<u32> {
        let child = self.command(name, args, extra, Output::Log, Output::Log)?;

        Ok(child.id())
    }

    /// Like `spawn` with chosen stdout and stderr; the child stays owned by the sandbox.
    pub fn command(
        &mut self,
        name: &str,
        args: &[&str],
        extra: &[(&str, String)],
        stdout: Output,
        stderr: Output,
    ) -> Result<&mut Child> {
        let mut env = self.env.clone();

        for (key, value) in extra {
            env.retain(|(name, _)| name != key);
            env.push(((*key).to_owned(), value.clone()));
        }

        environment::check(&self.root, &env)?;
        let log =
            File::create(self.root.join(format!("logs/{name}.log"))).map_err(|e| e.to_string())?;
        let wire = |output: Output| -> Result<Stdio> {
            Ok(match output {
                Output::Log => log.try_clone().map_err(|e| e.to_string())?.into(),
                Output::Pipe => Stdio::piped(),
                Output::Null => Stdio::null(),
            })
        };

        let (program, rest) = args.split_first().ok_or("empty command")?;
        let mut command = Command::new(program);
        command
            .args(rest)
            .env_clear()
            .envs(env)
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(wire(stdout)?)
            .stderr(wire(stderr)?);
        let child = command.spawn().map_err(|e| format!("{program}: {e}"))?;
        self.children.push(child);

        Ok(self.children.last_mut().expect("just pushed"))
    }

    fn start_bus(&mut self) -> Result<()> {
        let config = format!("--config-file={}/bus.conf", self.root.display());
        let args = ["dbus-daemon", "--nofork", "--print-address", &config];
        let bus = self.command("dbus", &args, &[], Output::Pipe, Output::Log)?;
        let stdout = bus.stdout.take().ok_or("dbus-daemon has no stdout")?;
        let mut address = String::new();
        BufReader::new(stdout)
            .read_line(&mut address)
            .map_err(|e| e.to_string())?;
        let expected = format!("{}/bus", self.root.display());

        if bus_path(address.trim())? != expected {
            return Err(format!("dbus-daemon listens on {address:?}"));
        }

        Ok(())
    }

    /// Blocks until pipewire creates its socket (it has no readiness signal; std has no
    /// inotify, so the file is polled as frame dumps are).
    fn start_pipewire(&mut self) -> Result<()> {
        self.spawn("pipewire", &["pipewire"], &[])?;
        let socket = self.root.join("run/pipewire-0");
        let deadline = Instant::now() + TIMEOUT;

        while !socket.exists() {
            if Instant::now() > deadline {
                return Err(format!("pipewire-0 not created in {}", socket.display()));
            }

            std::thread::sleep(Duration::from_millis(1));
        }

        Ok(())
    }

    /// Headless wm spawns the sibling wm-portal, which claims the backend name.
    fn start_wm(&mut self, size: &str, renderer: &str) -> Result<()> {
        let extra = environment::renderer(renderer)?;
        let wm = self.bin.join("wm").display().to_string();
        let frame = self.root.join("frame").display().to_string();
        let args = [
            wm.as_str(),
            "--backend",
            "headless",
            "--socket",
            SOCKET,
            "--size",
            size,
            "--renderer",
            renderer,
            "--dump",
            &frame,
        ];
        let child = self.command("wm", &args, &extra, Output::Pipe, Output::Log)?;
        let pid = child.id();
        let stdout = child.stdout.take().ok_or("wm has no stdout")?;
        let mut first = String::new();
        let _ = BufReader::new(stdout).read_line(&mut first);

        if first != format!("{SOCKET}\n") {
            return Err(fs::read_to_string(self.root.join("logs/wm.log")).unwrap_or_default());
        }

        self.wm_pid = pid;

        self.wait_owner(BACKEND)
    }

    fn start_frontend(&mut self) -> Result<()> {
        let frontend = environment::portal_libexec()?.join("xdg-desktop-portal");
        let frontend = frontend.display().to_string();
        self.spawn("xdg-desktop-portal", &[&frontend, "--verbose"], &[])?;

        self.wait_owner(DESKTOP)
    }

    fn start_capture(&mut self) -> Result<()> {
        let tool = crate::capture::tool(&self.bin).display().to_string();
        let pid = self.wm_pid.to_string();
        let args = [&tool, "sandbox", "--pid", &pid, "--label", "screencast"];
        let child = self.command("profile", &args, &[], Output::Pipe, Output::Log)?;
        let proc = Proc {
            pid: child.id(),
            stdin: None,
            stdout: child.stdout.take().map(BufReader::new),
            stderr: None,
        };

        self.capture = Some(Capture::adopt(proc));

        Ok(())
    }

    /// Blocks until `name` has an owner on the sandbox bus (`wm-bench portal wait-owner`).
    pub fn wait_owner(&mut self, name: &str) -> Result<()> {
        let tool = self.bin.join("wm-bench").display().to_string();
        let address = self.address.clone();
        let args = [&tool, "portal", "wait-owner", &address, name];
        let child = self.command("wait-owner", &args, &[], Output::Log, Output::Log)?;
        let status = child.wait().map_err(|e| e.to_string())?;

        status.success().then_some(()).ok_or_else(|| {
            let log = fs::read_to_string(self.root.join("logs/wait-owner.log"));
            format!(
                "{name} never appeared on the sandbox bus: {}",
                log.unwrap_or_default()
            )
        })
    }

    /// A flow-client surface; returns once it has entered the output.
    pub fn client(&mut self, color: &str) -> Result<()> {
        let helper = self.bin.join("examples/flow-client").display().to_string();
        let child = self.command("client", &[&helper, color], &[], Output::Null, Output::Pipe)?;
        let stderr = child.stderr.take().ok_or("flow-client has no stderr")?;
        // The reader thread keeps the pipe open, so the client never dies of SIGPIPE.
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stderr);
            let _ = sender.send(wait_line(&mut reader, "entered"));
            let _ = std::io::copy(&mut reader, &mut std::io::sink());
        });

        receiver
            .recv_timeout(TIMEOUT)
            .map_err(|_| "flow-client never entered".to_owned())?
            .map(drop)
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        if let Some(mut capture) = self.capture.take()
            && let Err(error) = capture.finish()
        {
            eprintln!("share-real: profile capture: {error}");
        }

        for child in self.children.iter_mut().rev() {
            let _ = Command::new("kill")
                .args(["-KILL", "--", &format!("-{}", child.id())])
                .stderr(Stdio::null())
                .status();
            let _ = child.wait();
        }

        let _ = fs::remove_dir_all(&self.root);
    }
}

/// A fresh 0700 directory under the temp dir, like `TemporaryDirectory(prefix=...)`.
fn make_root() -> Result<PathBuf> {
    let nanos = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_nanos());
    let name = format!("wm-share-real-{}-{nanos}", std::process::id());
    let root = std::env::temp_dir().join(name);
    fs::create_dir(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;

    fs::canonicalize(&root).map_err(|e| e.to_string())
}
