//! The compositor retains both display listeners across Xwayland generations.
use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, Read, Write},
    os::{
        fd::AsFd,
        linux::net::SocketAddrExt,
        unix::{
            ffi::OsStrExt,
            fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
            net::{SocketAddr, UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    process::{Child, Command},
};

use stilra_sys::{
    event::{Poll, Signals},
    fs::open_directory,
    inherit::descriptor,
    peercred::effective_uid,
};

use wayland_server::DisplayHandle;

use crate::{LISTENER, Launch, READY, TRANSFER, WIRE, XwmHost, acceleration, manager, ready};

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

/// Returns true only when `uid` is root or the current effective UID, and
/// group/world write permissions are absent unless protected by the sticky bit.
fn safe_socket_dir_meta(uid: u32, mode: u32, euid: u32) -> bool {
    let owner_ok = uid == 0 || uid == euid;
    let perm = mode & 0o7777;
    let writable_by_others = perm & 0o022 != 0;
    let sticky = perm & 0o1000 != 0;
    owner_ok && (!writable_by_others || sticky)
}

/// Opens `path` with `O_DIRECTORY | O_NOFOLLOW` and validates ownership and mode via `fstat`.
fn verify_socket_dir(path: &Path) -> io::Result<File> {
    let dir = open_directory(path)?;
    let meta = dir.metadata()?;
    if !meta.is_dir() || !safe_socket_dir_meta(meta.uid(), meta.mode(), effective_uid()) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("unsafe X11 socket directory: {}", path.display()),
        ));
    }
    Ok(dir)
}

/// Verifies `dir` and creates/verifies `dir/.X11-unix` without following symlinks.
fn open_verified_socket_dir(dir: &Path) -> io::Result<(File, File, PathBuf)> {
    let parent_fd = verify_socket_dir(dir)?;
    let sockets = dir.join(".X11-unix");
    match DirBuilder::new().mode(0o700).create(&sockets) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let sockets_fd = verify_socket_dir(&sockets)?;
    Ok((parent_fd, sockets_fd, sockets))
}

impl Server {
    pub fn reserve(dir: &Path, runtime: &Path, headless: bool) -> io::Result<Self> {
        let (_parent_fd, _sockets_fd, sockets) = open_verified_socket_dir(dir)?;

        // The flow runner shares one directory scan across its fresh sessions.
        // The hint can go stale, so still try every display under the normal locks.
        let first = headless
            .then(|| stilra_sys::test_string!("WM_TEST_X11_DISPLAY_START"))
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
        launch: &Launch,
    ) -> io::Result<()> {
        let (client, wayland) = UnixStream::pair()?;
        let (wm, xwm) = UnixStream::pair()?;
        let (ready, notify) = UnixStream::pair()?;
        let mut cmd = Command::new(launch.program);
        cmd.args([&self.display, "-rootless", "-terminate"]);
        let glamor = acceleration::configure(&mut cmd, launch.render_node);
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
        let peer = handle.insert_client(client, launch.peer.clone())?;
        let manager =
            manager::Manager::new(wm, poll, peer.id(), &self.cookie, launch.cursor.clone())?;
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

        if let Some(server) = self.running.as_mut() {
            server.manager.selection.clear(poll);
        }

        self.running = Some(running);
        Ok(())
    }

    pub fn update(&mut self, state: &mut impl XwmHost, poll: &Poll, token: u64) -> io::Result<()> {
        let Some(server) = self.running.as_mut() else {
            return Ok(());
        };

        let m = &mut server.manager;

        let result = if token == WIRE {
            m.dispatch(state, poll)
        } else if token >= TRANSFER {
            m.transfer(token, state, poll)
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

    pub fn ready(&mut self, state: &mut impl XwmHost, poll: &Poll) -> io::Result<()> {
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

    fn reset(&mut self, state: &mut impl XwmHost, poll: &Poll) -> io::Result<()> {
        if let Some(server) = self.running.as_mut() {
            server.manager.selection.clear(poll);
        }

        let lost = self.running.take();
        let early = lost.as_ref().is_some_and(|s| !s.announced);

        // A glamor failure keeps the pending connection queued: the listener restarts on shm.
        if early && !lost.is_some_and(|s| acceleration::retry(s.glamor)) {
            self.reject_pending()?;
        }

        state.x().events.clear();
        state.x().close.clear();
        state.xwayland_lost();

        self.listen(poll)
    }

    pub fn reap(&mut self, state: &mut impl XwmHost, poll: &Poll) -> io::Result<()> {
        if let Some(server) = self.running.as_mut()
            && server.child.try_wait()?.is_some()
        {
            self.reset(state, poll)?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn safe_socket_dir_meta_enforces_owner_and_sticky_bit() {
        let euid = 1000;
        assert!(safe_socket_dir_meta(0, 0o1777, euid));
        assert!(safe_socket_dir_meta(euid, 0o700, euid));
        assert!(safe_socket_dir_meta(euid, 0o755, euid));
        assert!(safe_socket_dir_meta(euid, 0o1777, euid));

        // Attacker-owned directory must be rejected regardless of mode.
        assert!(!safe_socket_dir_meta(1001, 0o1777, euid));
        assert!(!safe_socket_dir_meta(1001, 0o700, euid));

        // Group/world-writable without sticky bit must be rejected even if root/self-owned.
        assert!(!safe_socket_dir_meta(0, 0o777, euid));
        assert!(!safe_socket_dir_meta(0, 0o775, euid));
        assert!(!safe_socket_dir_meta(euid, 0o777, euid));
        assert!(!safe_socket_dir_meta(euid, 0o770, euid));
    }

    #[test]
    fn open_verified_socket_dir_rejects_symlink_and_non_sticky_writable_dir() {
        let base = std::env::temp_dir().join(format!("stilra-x11-dir-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        fs::set_permissions(&base, fs::Permissions::from_mode(0o700)).unwrap();

        // 1. Symlinked .X11-unix must be rejected by O_NOFOLLOW | O_DIRECTORY.
        let target = base.join("attacker");
        fs::create_dir_all(&target).unwrap();
        let sockets = base.join(".X11-unix");
        symlink(&target, &sockets).unwrap();
        assert!(open_verified_socket_dir(&base).is_err());
        fs::remove_file(&sockets).unwrap();

        // 2. World-writable non-sticky .X11-unix must be rejected.
        fs::create_dir(&sockets).unwrap();
        fs::set_permissions(&sockets, fs::Permissions::from_mode(0o777)).unwrap();
        let err = open_verified_socket_dir(&base).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);

        // 3. Sticky 0o1777 .X11-unix owned by self is accepted.
        fs::set_permissions(&sockets, fs::Permissions::from_mode(0o1777)).unwrap();
        assert!(open_verified_socket_dir(&base).is_ok());

        let _ = fs::remove_dir_all(&base);
    }
}
