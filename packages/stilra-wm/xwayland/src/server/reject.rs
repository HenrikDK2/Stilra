//! Turning X11 clients away when no Xwayland can serve them.
use std::{io, os::unix::net::UnixListener};
use stilra_sys::file_limit;

/// Accepts and drops every waiting client. Never an error: the compositor has to survive a
/// shortage of descriptors, which is also what may have stopped Xwayland.
pub(super) fn reject(listener: &UnixListener) {
    if let Err(e) = turn_away(listener) {
        stilra_log::warn!("app", "Cannot turn an X11 client away: {e}");
    }
}

fn turn_away(listener: &UnixListener) -> io::Result<()> {
    loop {
        let accepted = match listener.accept() {
            // The kernel asks for a descriptor before it looks whether anyone waits.
            Err(e) if file_limit::exhausted(&e) => file_limit::shed(|| listener.accept()).map(drop),
            accepted => accepted.map(drop),
        };

        match accepted {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            accepted => accepted?,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Server;
    use super::*;
    use std::{
        fs::{self, DirBuilder},
        os::unix::{fs::DirBuilderExt, net::UnixStream},
    };

    /// Running out of descriptors is what stops Xwayland from starting, and must not then end the
    /// session that turns its clients away.
    #[test]
    fn waiting_clients_are_turned_away_without_a_free_descriptor() {
        const CHILD: &str = "STILRA_X11_NOFILES_CHILD";

        if std::env::var_os(CHILD).is_none() {
            let name = "waiting_clients_are_turned_away_without_a_free_descriptor";
            let result = std::process::Command::new("sh")
                .args(["-c", "ulimit -n 64 && exec \"$@\"", "x11-limit"])
                .arg(std::env::current_exe().unwrap())
                .args([name, "--test-threads=1"])
                .env(CHILD, "1")
                .output()
                .unwrap();
            let output = String::from_utf8_lossy(&result.stdout);
            assert!(output.contains("running 1 test"), "{output}");
            assert!(
                result.status.success(),
                "{output}\n{}",
                String::from_utf8_lossy(&result.stderr)
            );
            return;
        }

        let base = std::env::temp_dir().join(format!("stilra-x11-reject-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        DirBuilder::new().mode(0o700).create(&base).unwrap();
        let sockets = base.join(".X11-unix");
        DirBuilder::new().mode(0o700).create(&sockets).unwrap();
        let server = Server::reserve(&base, &base, true).unwrap();
        let path = sockets.join(server.display.replace(':', "X"));
        // As the session does at startup; it holds one descriptor back.
        stilra_sys::file_limit::raise_to_hard().unwrap();
        let clients = [(); 3].map(|()| UnixStream::connect(&path).unwrap());
        let mut held = Vec::new();
        while let Ok(file) = fs::File::open("/dev/null") {
            held.push(file);
        }

        server.reject_pending();
        turn_away(&server.listeners[0]).expect("an empty queue is no failure");
        drop(held);
        assert_eq!(
            server.listeners[0].accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock,
            "nobody is left waiting"
        );
        drop(clients);
        drop(server);
        let _ = fs::remove_dir_all(&base);
    }
}
