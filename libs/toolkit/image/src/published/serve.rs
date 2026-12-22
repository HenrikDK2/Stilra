//! The service loop: one client per account at a time, accounts served side by side, so a
//! stalled client holds up only its own account.

use super::{accept, account_directory, store_as, valid_name};
use std::{
    fs,
    io::{self, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::Path,
    sync::{Arc, Mutex, PoisonError},
};
use stilra_sys::peercred;

/// Clients served at once across all accounts; more wait in the listen backlog.
pub const MAX_CLIENTS: usize = 16;

/// Accounts with a client in progress.
#[derive(Default)]
struct Gate {
    busy: Mutex<Vec<u32>>,
}

/// An admitted client's slot, released when dropped.
struct Pass {
    gate: Arc<Gate>,
    uid: u32,
}

impl Gate {
    /// A slot for `uid`, or `None` while that account already has a client or all slots are busy.
    fn admit(self: &Arc<Self>, uid: u32) -> Option<Pass> {
        let mut busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);

        if busy.contains(&uid) || busy.len() >= MAX_CLIENTS {
            return None;
        }

        busy.push(uid);

        Some(Pass {
            gate: Arc::clone(self),
            uid,
        })
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        let mut busy = self
            .gate
            .busy
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        busy.retain(|uid| *uid != self.uid);
    }
}

/// Why a client's frame was refused.
pub type Report = Arc<dyn Fn(&io::Error) + Send + Sync>;

/// Accept clients forever, storing their frames under `directory`. A client whose account is
/// already being served, or that finds every slot busy, is refused at once.
pub fn serve(listener: &UnixListener, directory: &Path, report: &Report) {
    serve_with(listener, directory, report, |stream| {
        Ok(peercred::peer_credentials(stream)?.uid)
    });
}

/// `serve` with the account of each client named by `account`.
fn serve_with(
    listener: &UnixListener,
    directory: &Path,
    report: &Report,
    account: impl Fn(&UnixStream) -> io::Result<u32>,
) {
    let gate = Arc::new(Gate::default());

    for stream in listener.incoming() {
        let admitted = stream.and_then(|stream| {
            let uid = account(&stream)?;
            let pass = gate.admit(uid).ok_or_else(|| {
                let _ = (&stream).write_all(b"B");
                super::invalid("busy")
            })?;

            Ok((stream, uid, pass))
        });

        match admitted {
            Ok((stream, uid, pass)) => {
                let (directory, done) = (directory.to_owned(), Arc::clone(report));
                let spawned = std::thread::Builder::new()
                    .name("backdrop-client".into())
                    .spawn(move || {
                        let stored = store_as(&stream, &directory, uid);
                        // The account's next frame may follow as soon as this one is accepted.
                        drop(pass);

                        if let Err(error) = stored.and_then(|()| accept(&stream)) {
                            done(&error);
                        }
                    });

                if let Err(error) = spawned {
                    report(&error);
                }
            }
            Err(error) => report(&error),
        }
    }
}

/// Remove temporary files that an interrupted write left in the accounts' directories.
pub fn sweep(directory: &Path) {
    let Ok(accounts) = fs::read_dir(directory) else {
        return;
    };

    for account in accounts.flatten() {
        let Some(uid) = account.file_name().to_str().and_then(|n| n.parse().ok()) else {
            continue;
        };
        let Ok(account) = account_directory(directory, uid, false) else {
            continue;
        };
        let Ok(entries) = fs::read_dir(&account) else {
            continue;
        };

        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();

            if orphan(&name) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

/// A temporary name from `AtomicWrite`: `.<output>.tmp-<pid>-<serial>`.
fn orphan(name: &str) -> bool {
    name.strip_prefix('.')
        .and_then(|rest| rest.split_once(".tmp-"))
        .is_some_and(|(output, _)| valid_name(output))
}

#[cfg(test)]
mod tests;
