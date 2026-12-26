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
            let Some(pass) = gate.admit(uid) else {
                (&stream).write_all(b"B")?;
                return Err(super::invalid("busy"));
            };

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
    let accounts = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return,
        Err(error) => return report_sweep(&error),
    };
    for account in accounts {
        if let Err(error) = account.and_then(|entry| sweep_account(directory, &entry)) {
            report_sweep(&error);
        }
    }
}

fn report_sweep(error: &io::Error) {
    eprintln!("Could not clean up wallpaper frames: {error}");
}

fn sweep_account(directory: &Path, entry: &fs::DirEntry) -> io::Result<()> {
    let Some(uid) = entry.file_name().to_str().and_then(|n| n.parse().ok()) else {
        return Ok(());
    };

    let (_handle, account) = account_directory(directory, uid, false)?;
    for item in fs::read_dir(account)? {
        let item = item?;
        if item.file_name().to_str().is_some_and(orphan) && item.file_type()?.is_file() {
            fs::remove_file(item.path())?;
        }
    }
    Ok(())
}

fn orphan(name: &str) -> bool {
    name.strip_prefix('.')
        .and_then(|rest| rest.rsplit_once(".tmp-"))
        .is_some_and(|(output, suffix)| {
            let Some((pid, serial)) = suffix.split_once('-') else {
                return false;
            };

            let canonical = |n: &str| {
                n.as_bytes().iter().all(u8::is_ascii_digit) && (n == "0" || !n.starts_with('0'))
            };
            valid_name(output)
                && canonical(pid)
                && pid.parse::<u32>().is_ok_and(|v| v > 0)
                && canonical(serial)
                && serial.parse::<u64>().is_ok()
        })
}

#[cfg(test)]
mod tests;
