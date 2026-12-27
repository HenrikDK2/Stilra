use super::{snapshot, snapshot_since, start, stop};
use std::{
    cell::RefCell,
    fs,
    io::{self, BufWriter, Write},
    os::{
        fd::{AsFd, BorrowedFd},
        unix::net::UnixDatagram,
    },
    path::{Path, PathBuf},
};

use stilra_os_api::AtomicWrite;

/// Nonblocking profile command endpoint for an existing event loop.
///
/// ```no_run
/// let control = stilra_trace::profile::Endpoint::bind("/run/user/1000/wayland-1.profile".into())?;
/// // Register control.as_fd() with the event loop, then call dispatch on readiness.
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct Endpoint {
    socket: UnixDatagram,
    path: PathBuf,
    dump_error: RefCell<Option<String>>,
}

impl Endpoint {
    /// Bind an owner-only endpoint. The socket path is removed on drop.
    pub fn bind(path: PathBuf) -> io::Result<Self> {
        let endpoint = Self {
            socket: stilra_os_api::private_socket::bind_datagram(&path)?,
            path,
            dump_error: RefCell::default(),
        };

        Ok(endpoint)
    }

    /// Register a component in the current Wayland session, when there is one.
    pub fn component() -> io::Result<Option<Self>> {
        if std::env::var("STILRA_PROFILE").as_deref() == Ok("1") {
            start();
        }

        let (Some(runtime), Some(display)) = (
            stilra_os_api::xdg::runtime_dir(),
            std::env::var_os("WAYLAND_DISPLAY"),
        ) else {
            return Ok(None);
        };

        let display = runtime.join(display);
        let mut path = display.into_os_string();
        path.push(format!(".profile.{}", std::process::id()));

        Self::bind(path.into()).map(Some)
    }

    /// Handle one request, replying to a named peer.
    pub fn dispatch(&self, command: impl FnOnce(&str) -> io::Result<String>) -> io::Result<()> {
        self.dispatch_deferred(|text, _| command(text).map(Some))
    }

    /// Like [`Endpoint::dispatch`], but the handler may take the [`Replier`] and answer later
    /// from another thread by returning `Ok(None)`. Errors returned after taking it are lost,
    /// so move it last.
    pub fn dispatch_deferred(
        &self,
        command: impl FnOnce(&str, Replier) -> io::Result<Option<String>>,
    ) -> io::Result<()> {
        let mut request = [0; 4096];

        let (size, sender) = match self.socket.recv_from(&mut request) {
            Ok(message) => message,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
            Err(error) => return Err(error),
        };

        let replier = Replier {
            socket: Some(std::sync::Arc::new(self.socket.try_clone()?)),
            target: sender.as_pathname().map(Path::to_owned),
        };

        // Loop-thread block time of one control handler: arg0 request bytes.
        let block = super::span("control-handler", || [size as u64, 0, 0, 0]);

        let result = stilra_os_api::private_socket::decode(&request[..size], request.len())
            .and_then(|text| command(text, replier.clone()));
        drop(block);

        match result {
            Ok(Some(reply)) => replier.send(&reply),
            Ok(None) => {}
            Err(error) => replier.send(&format!("error {error}")),
        }

        Ok(())
    }

    /// Handle start, stop, dump and a barrier for a GUI process.
    pub fn dispatch_component(&self) -> io::Result<()> {
        self.dispatch_component_with(|| {})
    }

    /// Handle component commands and sample live owners before a memory export.
    pub fn dispatch_component_with(&self, sample: impl FnOnce()) -> io::Result<()> {
        self.dispatch(|command| {
            if super::enabled()
                && (command == "memory"
                    || command.starts_with("dump ")
                    || command.starts_with("rolling "))
            {
                super::sample_ring_memory();
                sample();
                super::finish_memory_sample();
            }

            match command {
                "start" => {
                    self.dump_error.replace(None);
                    super::heap::start_capture();
                    start();
                }
                "stop" => {
                    stop();
                }
                "memory" => {}
                "sync" => {
                    if let Some(error) = self.dump_error.borrow().as_ref() {
                        return Err(io::Error::other(error.clone()));
                    }
                }
                command if command.starts_with("dump ") => {
                    let result = dump_component(Path::new(&command[5..]), None);
                    self.dump_error
                        .replace(result.as_ref().err().map(ToString::to_string));
                    result?;
                }
                command if command.starts_with("rolling ") => {
                    let (cutoff, directory) = command[8..]
                        .split_once(' ')
                        .ok_or_else(|| io::Error::other("expected rolling cutoff directory"))?;
                    let cutoff = cutoff.parse().map_err(io::Error::other)?;
                    let result = dump_component(Path::new(directory), Some(cutoff));
                    self.dump_error
                        .replace(result.as_ref().err().map(ToString::to_string));
                    result?;
                }
                _ => {
                    return Err(io::Error::other(
                        "expected start, stop, memory, sync or dump directory",
                    ));
                }
            }

            Ok(String::from("ok"))
        })
    }
}

/// Answers one request, possibly from another thread.
#[derive(Clone)]
pub struct Replier {
    socket: Option<std::sync::Arc<UnixDatagram>>,
    target: Option<PathBuf>,
}

impl Replier {
    /// Send the reply text to the requesting peer, if it named one.
    pub fn send(&self, reply: &str) {
        if let (Some(socket), Some(target)) = (&self.socket, &self.target)
            && let Err(error) = socket.send_to(reply.as_bytes(), target)
        {
            eprintln!("profile reply to {} failed: {error}", target.display());
        }
    }
}

impl AsFd for Endpoint {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.socket.as_fd()
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_file(&self.path)
            && error.kind() != io::ErrorKind::NotFound
        {
            eprintln!("remove {}: {error}", self.path.display());
        }
    }
}

/// Forward a command to component sockets for this compositor.
pub fn forward_components(server: &Path, command: &str) -> io::Result<()> {
    let Some((parent, name)) = server
        .parent()
        .zip(server.file_name().and_then(|name| name.to_str()))
    else {
        return Ok(());
    };

    let socket = UnixDatagram::unbound()?;
    socket.set_nonblocking(true)?;

    let mut failures = Vec::new();
    for entry in fs::read_dir(parent)? {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                failures.push(error.to_string());
                continue;
            }
        };
        if entry
            .file_name()
            .to_str()
            .and_then(|file| file.strip_prefix(name)?.strip_prefix('.'))
            .and_then(|suffix| suffix.parse::<u32>().ok())
            .is_some()
            && let Err(error) = socket.send_to(command.as_bytes(), entry.path())
        {
            failures.push(format!("{}: {error}", entry.path().display()));
        }
    }

    if failures.is_empty() {
        return Ok(());
    }

    let error = io::Error::other(format!(
        "profile forwarding failed: {}",
        failures.join(", ")
    ));
    eprintln!("{error}");
    Err(error)
}

fn dump_component(directory: &Path, cutoff: Option<u64>) -> io::Result<()> {
    if !directory.is_absolute() {
        return Err(io::Error::other("profile directory must be absolute"));
    }

    let recording = cutoff.map_or_else(snapshot, snapshot_since);
    let executable = std::env::current_exe()?;
    let component = executable
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("component");
    let name = format!("{component}-{}.trace.json", std::process::id());
    let path = directory.join(name);

    AtomicWrite::private(&path)
        .write_with(|file| {
            let mut out = BufWriter::new(file);
            recording.write_chrome(&mut out)?;
            out.flush()
        })
        .map_err(|error| io::Error::other(format!("{}: {error}", path.display())))?;

    let rings = super::ring_bytes();
    let wakeups = directory.join(format!("{component}-{}.wakeups.json", std::process::id()));

    AtomicWrite::private(&wakeups)
        .write_with(|file| {
            let mut out = BufWriter::new(file);
            super::write_wakeups(&mut out, component, rings)?;
            out.flush()
        })
        .map_err(|error| io::Error::other(format!("{}: {error}", wakeups.display())))?;

    let cpu = directory.join(format!("{component}-{}.cpu.json", std::process::id()));

    AtomicWrite::private(&cpu)
        .write_with(|file| {
            let mut out = BufWriter::new(file);
            super::write_cpu_samples(&mut out, component)?;
            out.flush()
        })
        .map_err(|error| io::Error::other(format!("{}: {error}", cpu.display())))?;

    let heap = directory.join(format!("{component}-{}.heap.json", std::process::id()));

    AtomicWrite::private(&heap)
        .write_with(|file| {
            let mut out = BufWriter::new(file);
            super::heap::write(&mut out, component)?;
            out.flush()
        })
        .map_err(|error| io::Error::other(format!("{}: {error}", heap.display())))?;

    write_opt_switches(directory, component)
}

/// `<component>-<pid>.opt.json`: the component's `opt_switches` counters (test-switch builds).
fn write_opt_switches(directory: &Path, component: &str) -> io::Result<()> {
    if !stilra_sys::test_switch::ENABLED {
        return Ok(());
    }
    let path = directory.join(format!("{component}-{}.opt.json", std::process::id()));

    AtomicWrite::private(&path)
        .write_with(|file| {
            let mut out = BufWriter::new(file);
            super::opt_switches::write_component(&mut out, component)?;
            out.flush()
        })
        .map_err(|error| io::Error::other(format!("{}: {error}", path.display())))
}
