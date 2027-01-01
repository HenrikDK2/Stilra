//! Keeps the latest connection attempt per owner and share, as a closed
//! reason. Callers hold the pin lock; the file sits next to the pins.
use std::{fs, net::IpAddr, path::Path};
use stilra_os::AtomicWrite;
use stilra_samba_admin::{
    attempt::{self, Attempt, Reason},
    devices::now,
};

/// An opened share clears its entry (`None`); a refusal replaces it.
/// Whether the file changed enough to republish the owner's view.
pub fn note(owner: u32, share: &str, peer: IpAddr, reason: Option<Reason>) -> bool {
    update(
        Path::new(attempt::ATTEMPTS),
        owner,
        share,
        peer,
        reason,
        now(),
    )
}

/// For the daemon: takes the pin lock the connection check also holds.
pub fn note_locked(owner: u32, share: &str, peer: IpAddr, reason: Reason) -> bool {
    use std::os::unix::fs::OpenOptionsExt;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(Path::new(stilra_samba_admin::devices::PINS).with_file_name("lock"));
    match lock {
        Ok(lock) if lock.lock().is_ok() => note(owner, share, peer, Some(reason)),
        _ => false,
    }
}

fn update(
    path: &Path,
    owner: u32,
    share: &str,
    peer: IpAddr,
    reason: Option<Reason>,
    at: u64,
) -> bool {
    let mut list = fs::read(path)
        .ok()
        .and_then(|bytes| attempt::decode(&bytes))
        .unwrap_or_default();
    let share = share.to_lowercase();
    let before = list.clone();
    match reason {
        None => list.retain(|a| (a.owner, &a.share) != (owner, &share)),
        Some(reason) => attempt::record(
            &mut list,
            Attempt {
                owner,
                share,
                peer,
                at,
                reason,
            },
        ),
    }
    if list == before {
        return false;
    }
    AtomicWrite::private(path)
        .write(attempt::encode(&list).as_bytes())
        .is_ok()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn refusals_replace_and_an_opened_share_clears() {
        let dir = std::env::temp_dir().join(format!("attempts-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("attempts.json");
        let peer: IpAddr = "192.0.2.9".parse().unwrap();
        let read = || attempt::decode(&fs::read(&path).unwrap()).unwrap();
        assert!(update(
            &path,
            1000,
            "Photos",
            peer,
            Some(Reason::DeviceWaiting),
            5
        ));
        assert!(!update(
            &path,
            1000,
            "photos",
            peer,
            Some(Reason::DeviceWaiting),
            5
        ));
        assert!(update(&path, 1000, "photos", peer, Some(Reason::Banned), 6));
        assert_eq!(read().len(), 1);
        assert_eq!(read()[0].reason, Reason::Banned);
        assert!(update(&path, 1000, "photos", peer, None, 7));
        assert!(read().is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }
}
