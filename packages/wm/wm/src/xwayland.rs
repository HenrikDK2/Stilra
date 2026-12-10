//! The compositor retains both display listeners across Xwayland generations.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::{
        fd::AsFd,
        linux::net::SocketAddrExt,
        unix::{
            ffi::OsStrExt,
            fs::OpenOptionsExt,
            net::{SocketAddr, UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::Arc,
};

use stilra_sys::{
    event::{Poll, Signals},
    inherit::descriptor,
};

use wayland_server::DisplayHandle;

mod acceleration;
pub use acceleration::set as set_acceleration;
pub(crate) mod interactive;
mod manager;
mod ready;
mod selection;
pub use manager::WIRE;
pub use selection::FIRST as TRANSFER;
pub struct Peer;
impl wayland_server::backend::ClientData for Peer {
    fn initialized(&self, client: wayland_server::backend::ClientId) {
        crate::diagnostics::private_client(&client, "Xwayland", "client connected");
    }

    fn disconnected(
        &self,
        client: wayland_server::backend::ClientId,
        reason: wayland_server::backend::DisconnectReason,
    ) {
        crate::diagnostics::private_client(&client, "Xwayland", "client disconnected");
        crate::diagnostics::disconnected(client, reason);
    }
}

pub const LISTENER: u64 = 1 << 62;
pub const READY: u64 = LISTENER + 1;

struct Remove(PathBuf);
impl Drop for Remove {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub struct Server {
    pub display: String,
    authority: Remove,
    cookie: [u8; 16],
    listeners: [UnixListener; 2],
    _socket: Remove,
    _lock: Remove,
    running: Option<Running>,
}

struct Running {
    child: Child,
    ready: Option<ready::Notice>,
    announced: bool,
    glamor: bool,
    manager: manager::Manager,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Server {
    pub fn reserve(dir: &Path, runtime: &Path, headless: bool) -> io::Result<Self> {
        let sockets = dir.join(".X11-unix");
        fs::create_dir_all(&sockets)?;

        // The flow runner shares one directory scan across its fresh sessions.
        // The hint can go stale, so still try every display under the normal locks.
        let first = headless
            .then(|| std::env::var("WM_TEST_X11_DISPLAY_START").ok())
            .flatten()
            .and_then(|value| value.parse::<std::num::NonZeroU16>().ok())
            .map_or(1, std::num::NonZeroU16::get);

        for n in (first..=u16::MAX).chain(1..first) {
            let path = dir.join(format!(".X{n}-lock"));

            let mut file = match File::create_new(&path) {
                Ok(file) => file,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            };

            let lock = Remove(path);
            writeln!(file, "{:>10}", std::process::id())?;
            let path = sockets.join(format!("X{n}"));
            let addr = SocketAddr::from_abstract_name(path.as_os_str().as_bytes())?;

            let abstract_socket = match UnixListener::bind_addr(&addr) {
                Err(e) if e.kind() == io::ErrorKind::AddrInUse => continue,
                result => result?,
            };

            let socket = match UnixListener::bind(&path) {
                Err(e) if e.kind() == io::ErrorKind::AddrInUse => continue,
                result => result?,
            };

            let socket_path = Remove(path);
            let mut cookie = [0; 16];
            File::open("/dev/urandom")?.read_exact(&mut cookie)?;
            let number = n.to_string();
            let auth = runtime.join(format!("wm-X{n}-{}.auth", std::process::id()));
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&auth)?;
            let authority = Remove(auth);
            file.write_all(&u16::MAX.to_be_bytes())?;

            for field in [
                b"".as_slice(),
                number.as_bytes(),
                b"MIT-MAGIC-COOKIE-1",
                &cookie,
            ] {
                file.write_all(&(field.len() as u16).to_be_bytes())?;
                file.write_all(field)?;
            }
            socket.set_nonblocking(true)?;
            abstract_socket.set_nonblocking(true)?;
            let paths = [socket_path.0.clone(), lock.0.clone(), authority.0.clone()];
            // Release aborts on panic, so destructors alone cannot unlink these names.
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                for path in &paths {
                    let _ = fs::remove_file(path);
                }

                previous(info);
            }));
            return Ok(Self {
                display: format!(":{n}"),
                listeners: [socket, abstract_socket],
                _socket: socket_path,
                authority,
                cookie,
                _lock: lock,
                running: None,
            });
        }

        Err(io::ErrorKind::AddrInUse.into())
    }

    pub fn authority(&self) -> &Path {
        &self.authority.0
    }

    pub fn listen(&self, poll: &Poll) -> io::Result<()> {
        for fd in &self.listeners {
            poll.watch(fd.as_fd(), LISTENER)?;
        }

        Ok(())
    }

    pub fn start(
        &mut self,
        poll: &Poll,
        signals: &Signals,
        handle: &mut DisplayHandle,
    ) -> io::Result<()> {
        let (client, wayland) = UnixStream::pair()?;
        let (wm, xwm) = UnixStream::pair()?;
        let (ready, notify) = UnixStream::pair()?;
        let program = std::path::Path::new("Xwayland");
        // In-process cases may replace Xwayland with a glamor that fails to start.
        #[cfg(feature = "testing")]
        let program = crate::testing::glamor_stub().unwrap_or(program);
        let mut cmd = Command::new(program);
        cmd.args([&self.display, "-rootless", "-terminate"]);
        let glamor = acceleration::configure(&mut cmd);
        cmd.args(["-nolisten", "tcp"]);
        cmd.arg("-auth").arg(self.authority());

        for fd in &self.listeners {
            let number = descriptor(&mut cmd, fd)?;
            cmd.arg("-listenfd").arg(number.to_string());
        }

        let socket = descriptor(&mut cmd, wayland)?;
        let manager = descriptor(&mut cmd, xwm)?;
        let displayfd = descriptor(&mut cmd, notify)?;
        cmd.env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("XAUTHORITY")
            .env("WAYLAND_SOCKET", socket.to_string())
            .arg("-wm")
            .arg(manager.to_string())
            .arg("-displayfd")
            .arg(displayfd.to_string());
        signals.restore_in_child(&mut cmd);
        let peer = handle.insert_client(client, Arc::new(Peer))?;
        let manager = manager::Manager::new(wm, poll, peer.id(), &self.cookie)?;
        poll.watch(ready.as_fd(), READY)?;
        let notice = ready::Notice::new(ready)?;
        let running = Running {
            child: cmd.spawn()?,
            ready: Some(notice),
            announced: false,
            glamor,
            manager,
        };

        for (i, fd) in self.listeners.iter().enumerate() {
            if let Err(e) = poll.unwatch(fd.as_fd()) {
                for previous in &self.listeners[..i] {
                    poll.watch(previous.as_fd(), LISTENER)?;
                }

                return Err(e);
            }
        }

        self.running = Some(running);
        Ok(())
    }

    pub fn update(&mut self, state: &mut crate::State, poll: &Poll, token: u64) -> io::Result<()> {
        let Some(server) = self.running.as_mut() else {
            return Ok(());
        };

        let m = &mut server.manager;

        let result = if token == WIRE {
            m.dispatch(state, poll)
        } else if token >= TRANSFER {
            m.transfer(token)
        } else {
            Ok(())
        }
        .and_then(|()| m.sync(state, poll));

        if let Err(e) = result {
            if e.kind() != io::ErrorKind::UnexpectedEof {
                stilra_log::warn!("app", "Xwayland disconnected: {e}");
            }

            self.reset(state, poll)?;
        }

        Ok(())
    }

    pub fn rematch_classes(&mut self) {
        if let Some(server) = &mut self.running {
            server.manager.rematch_classes();
        }
    }

    pub fn ready(&mut self, state: &mut crate::State, poll: &Poll) -> io::Result<()> {
        if let Some(server) = self.running.as_mut()
            && let Some(notice) = server.ready.as_mut()
        {
            match notice.complete(&self.display.as_bytes()[1..]) {
                Ok(false) => {}
                Ok(true) => {
                    server.announced = true;
                    server.ready.take();
                }
                Err(_) => self.reset(state, poll)?,
            }
        }

        Ok(())
    }

    pub fn reject_pending(&self) -> io::Result<()> {
        for fd in &self.listeners {
            loop {
                match fd.accept() {
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e),
                }
            }
        }

        Ok(())
    }

    fn reset(&mut self, state: &mut crate::State, poll: &Poll) -> io::Result<()> {
        let lost = self.running.take();
        let early = lost.as_ref().is_some_and(|s| !s.announced);

        // A glamor failure keeps the pending connection queued: the listener restarts on shm.
        if early && !lost.is_some_and(|s| acceleration::retry(s.glamor)) {
            self.reject_pending()?;
        }

        if state.clipboard.x_text.is_some() {
            state.set_x_text(None);
        }

        state.clipboard.writes.clear();
        state.xevents.clear();
        state.xclose.clear();
        let mut changed = false;

        for surf in &mut state.surfaces {
            if surf.xwindow.take().is_some() {
                state.model.remove(surf.id);

                if let Some(r) = surf.rect.take() {
                    state.dirty.add(r);
                }

                surf.mapped = false;
                changed = true;
            }
        }

        if changed {
            state.arrange();
        }

        self.listen(poll)
    }

    pub fn reap(&mut self, state: &mut crate::State, poll: &Poll) -> io::Result<()> {
        if let Some(server) = self.running.as_mut()
            && server.child.try_wait()?.is_some()
        {
            self.reset(state, poll)?;
        }

        Ok(())
    }
}

mod buttons;
mod keys;
pub use keys::{FocusDelivery, Keys, Mode, RoutedKey};
