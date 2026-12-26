//! Open connections. Samba keeps serving a share that was removed or
//! restricted to everyone who has it open, with the rights they had, until
//! it is told to close it.
use crate::{policy, units};
use std::{fs, io, path::Path};
use stilra_os_api::AtomicWrite;
use stilra_samba_admin::{Error, Export, valid_name};

/// Shares to close, written before shares.conf changes and removed once they
/// are closed. A helper that dies in between leaves it to the next one.
const CLOSING: &str = "/var/lib/stilra-samba/closing";

/// The shares of `before` that `after` ends, or takes a person, a right or a
/// network from. Samba's own `close-denied-share` is no help: it leaves a
/// person who may now only view writing, and with `force user` it closes the
/// share for everyone. Whoever may still connect does so again.
pub(super) fn narrowed(before: &[Export], after: &[Export]) -> Vec<String> {
    let kept = |old: &Export| {
        after.iter().any(|new| {
            let people = new.people();
            (&new.path, &new.name, &new.available) == (&old.path, &old.name, &old.available)
                && old.readers.iter().all(|person| people.contains(person))
                && old
                    .writers
                    .iter()
                    .all(|person| new.writers.contains(person))
        })
    };
    before
        .iter()
        .filter(|old| !kept(old))
        .map(|old| old.name.clone())
        .collect()
}

/// What ending connections asks of the system.
trait Samba {
    fn running(&mut self) -> bool;
    fn reload(&mut self) -> Result<(), Error>;
    fn close(&mut self, share: &str) -> Result<(), Error>;
    fn restart(&mut self) -> Result<(), Error>;
    fn stop(&mut self) -> Result<(), Error>;
}

struct Installed;

impl Samba for Installed {
    fn running(&mut self) -> bool {
        // Unknown counts as running: then someone may be connected.
        units::smbd_running().unwrap_or(true)
    }

    fn reload(&mut self) -> Result<(), Error> {
        policy::reload()
    }

    fn close(&mut self, share: &str) -> Result<(), Error> {
        policy::close(share)
    }

    fn restart(&mut self) -> Result<(), Error> {
        units::restart_smbd()
    }

    fn stop(&mut self) -> Result<(), Error> {
        units::stop_smbd()
    }
}

/// Say which shares the coming change must close.
pub(super) fn announce(shares: &[String]) -> Result<(), Error> {
    announce_in(Path::new(CLOSING), shares)
}

/// Close every announced share for everyone connected.
pub(super) fn end() -> Result<(), Error> {
    end_in(Path::new(CLOSING), &mut Installed)
}

fn announced(path: &Path) -> Result<Vec<String>, Error> {
    match stilra_sys::fs::read_regular_limited(path, 1 << 20) {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes)
            .lines()
            .map(str::to_owned)
            .collect()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(Error::Unavailable),
    }
}

fn announce_in(path: &Path, shares: &[String]) -> Result<(), Error> {
    if shares.is_empty() {
        return Ok(());
    }
    let mut all = announced(path)?;
    all.extend(shares.iter().cloned());
    AtomicWrite::private(path)
        .write((all.join("\n") + "\n").as_bytes())
        .map_err(|_| Error::Failed)
}

fn end_in(path: &Path, samba: &mut impl Samba) -> Result<(), Error> {
    let shares = announced(path)?;
    if shares.is_empty() {
        return Ok(());
    }
    end_with(&shares, samba)?;
    fs::remove_file(path).map_err(|_| Error::Failed)
}

/// A Samba that can't be told to close a share is restarted, which ends
/// every connection, and stopped if it doesn't come back.
fn end_with(shares: &[String], samba: &mut impl Samba) -> Result<(), Error> {
    if !samba.running() {
        return Ok(());
    }
    let mut told = samba.reload();
    for share in shares {
        // Anything but a share's name means the list is damaged.
        let closed = if valid_name(share) {
            samba.close(share)
        } else {
            Err(Error::Invalid)
        };
        told = closed.and(told);
    }
    told.or_else(|_| samba.restart()).or_else(|_| samba.stop())
}

#[cfg(test)]
mod tests;
