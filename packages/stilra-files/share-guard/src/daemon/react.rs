//! Journal records to lockouts, blocks, bans and notices.
use std::{
    fs::{self, OpenOptions},
    io,
    net::IpAddr,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
};
use stilra_os::AtomicWrite;
use stilra_samba_admin::{DIRECTORY, devices::Device, people, uid_of, view};
use stilra_share_guard::{
    audit::{self, CheckKind, Event},
    check,
    defense::{Action, Source},
    notice::{self, Notice},
};

use super::state::Guard;
use crate::tools::{self, SAMBA_CONFIG};

fn locked(account: &str) -> bool {
    let Ok(text) = tools::output(
        option_env!("STILRA_PDBEDIT"),
        &["-s", SAMBA_CONFIG, "-L", "-v", "-u", account],
    ) else {
        return false;
    };
    String::from_utf8_lossy(&text).lines().any(|line| {
        line.strip_prefix("Account Flags:")
            .is_some_and(|flags| flags.contains('L'))
    })
}

/// The helper's state lock, held while the guard writes shared state.
pub(super) fn with_lock<T>(write: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    let lock = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(Path::new(DIRECTORY).join("lock"))?;
    lock.lock()?;
    write()
}

impl Guard {
    fn source(&self, ip: IpAddr) -> Source {
        let device = tools::neighbour(ip)
            .and_then(|n| check::device(&n, &self.allowed))
            .unwrap_or(Device::Ip(ip));
        Source { device, ip }
    }

    pub(super) fn person(&self, account: &str) -> Option<&people::Person> {
        self.people.iter().find(|p| p.account == account)
    }

    /// The owner's folder that lists `account`, for the notice text.
    fn folder(&self, account: &str, share: Option<&str>) -> String {
        share
            .and_then(|s| self.exports.iter().find(|e| e.name.eq_ignore_ascii_case(s)))
            .or_else(|| {
                self.exports
                    .iter()
                    .find(|e| e.people().iter().any(|p| p == account))
            })
            .map_or_else(|| "your shared folders".into(), |e| e.name.clone())
    }

    pub fn journal(&mut self, line: &[u8]) {
        let Some(event) = audit::event(line) else {
            return;
        };
        let now = stilra_samba_admin::devices::now();
        let (account, share) = match &event {
            Event::SignIn { account, .. } => (account.clone(), None),
            Event::Check { account, share, .. } => (account.clone(), Some(share.clone())),
        };
        let known = self.person(&account).is_some();
        let source = match &event {
            Event::Check {
                device: Some(device),
                ip,
                ..
            } => Source {
                device: *device,
                ip: *ip,
            },
            _ => self.source(event.ip()),
        };
        // The connection check records its own sightings.
        if matches!(event, Event::SignIn { .. }) {
            super::naming::sighted(source);
        }
        if let Event::Check { kind, .. } = &event
            && matches!(kind, CheckKind::NewDevice | CheckKind::Pinned)
        {
            self.new_device(&account, source, *kind == CheckKind::NewDevice);
        }
        if let Event::SignIn { status, ip, .. } = &event {
            self.attempt(&account, status, *ip);
        }
        let mut actions = Vec::new();
        if event.failed() {
            let named = known.then_some(account.as_str());
            actions.extend(self.defense.failure(now, source, named));
        }
        if let Event::SignIn { status, .. } = &event
            && known
            && (status == "NT_STATUS_ACCOUNT_LOCKED_OUT" || (event.failed() && locked(&account)))
        {
            let owner = self.person(&account).map(|p| p.owner);
            actions.extend(self.defense.lockout(now, &account, owner));
        }
        for action in actions {
            self.act(action, &account, source, share.as_deref(), now);
        }
    }

    #[expect(
        clippy::redundant_clone,
        reason = "perf-ok: security code left unchanged; clone kept as reviewed"
    )]
    fn act(
        &mut self,
        action: Action,
        account: &str,
        source: Source,
        share: Option<&str>,
        now: u64,
    ) {
        let owner = self.person(account).map(|p| (p.owner, p.name.clone()));
        let folder = self.folder(account, share);
        match action {
            Action::Block { devices, secs } => {
                let cause = |d: &Device| {
                    let own = *d == source.device || *d == Device::Ip(source.ip);
                    if own { source.device } else { *d }
                };
                let until = now.saturating_add(secs);
                for d in &devices {
                    if self.defense.bans.is_banned(d) {
                        continue;
                    }
                    let c = cause(d);
                    if let Some(existing) = self.blocks.iter_mut().find(|(dev, _, _)| dev == d) {
                        existing.1 = existing.1.max(until);
                        existing.2 = c;
                    } else {
                        self.blocks.push((*d, until, c));
                    }
                }
                // An unknown user name tells no owner apart: tell each owner.
                let address = source.ip.to_string();
                let targets: Vec<(u32, String)> = match &owner {
                    Some((uid, _)) => vec![(*uid, folder.clone())],
                    None => {
                        let mut seen = std::collections::BTreeMap::new();
                        for export in &self.exports {
                            if let Some(uid) = uid_of(&export.owner) {
                                seen.entry(uid).or_insert_with(|| export.name.clone());
                            }
                        }
                        seen.into_iter().collect()
                    }
                };
                for (uid, folder) in targets {
                    self.notify(uid, &Notice::device_blocked(&address, &folder));
                }
                self.dirty = true;
            }
            Action::Ban { devices, .. } => {
                self.blocks
                    .retain(|(device, _, _)| !devices.contains(device));
                self.dirty = true;
            }
            Action::Disable { account } => {
                self.disable(&account);
                if let Some((uid, name)) = owner {
                    self.notify(uid, &Notice::banned(&name, &folder));
                }
            }
            Action::Lockout { account } => {
                if let Some((uid, name)) = owner {
                    self.notify(uid, &Notice::lockout(&name, &folder));
                }
                tools::journal("stilra-share-guard", &format!("{account} locked out"), &[]);
            }
            Action::Save => self.save_bans(),
        }
    }

    /// Keep why a sign-in failed for the owner's view: the person's owner,
    /// or every owner for a name that is nobody's.
    fn attempt(&self, account: &str, status: &str, ip: IpAddr) {
        let known = self.person(account).map(|p| p.owner);
        let login = stilra_samba_admin::accounts()
            .is_ok_and(|names| names.iter().any(|n| n.eq_ignore_ascii_case(account)));
        let Some(reason) = audit::sign_in_reason(status, known.is_some(), login) else {
            return;
        };
        let owners: std::collections::BTreeSet<u32> = match known {
            Some(owner) => [owner].into(),
            None => self
                .exports
                .iter()
                .filter_map(|e| uid_of(&e.owner))
                .collect(),
        };
        let mut changed = false;
        for owner in owners {
            changed |= crate::attempts::note_locked(owner, "", ip, reason);
        }
        if changed {
            let _ = view::publish();
        }
    }

    /// Write the bans and strikes, merged into the helper's latest file.
    pub(super) fn save_bans(&mut self) {
        let defense = &mut self.defense;
        let _ = with_lock(|| {
            let on_disk = super::disk::read_bans().ok_or(io::ErrorKind::InvalidData)?;
            let text = defense.merge(on_disk).encode();
            let text = text.ok_or(io::ErrorKind::InvalidData)?;
            AtomicWrite::private(stilra_samba_admin::devices::BANS).write(text.as_bytes())?;
            view::publish()
        });
    }

    fn disable(&mut self, account: &str) {
        if tools::output(
            option_env!("STILRA_PDBEDIT"),
            &["-s", SAMBA_CONFIG, "-c", people::DISABLE, "-u", account],
        )
        .is_err()
        {
            eprintln!("stilra-share-guard: pdbedit could not disable {account}");
        }
        let _ = with_lock(|| {
            let mut list = stilra_samba_admin::people()?;
            for person in list.iter_mut().filter(|p| p.account == account) {
                person.disabled = true;
            }
            let text = people::encode(&list).ok_or(io::ErrorKind::InvalidData)?;
            AtomicWrite::private(people::PEOPLE).write(text.as_bytes())?;
            view::publish()
        });
    }

    pub(super) fn notify(&mut self, uid: u32, notice: &Notice) {
        self.notices += 1;
        let root = Path::new(notice::DIRECTORY);
        if !matches!(leave(root, uid, self.notices, notice), Ok(true)) {
            tools::journal(
                "stilra-share-guard",
                "couldn't leave a notice for the owner",
                &[],
            );
        }
    }
}

/// Leave a notice for the owner's session in a directory only they can
/// enter. The notice stays root's: the directory is the owner's, so nothing
/// there changes ownership by path. At most [`notice::MAX_WAITING`] wait, so
/// a flood cannot fill `/run`. `false` when the notice was dropped.
fn leave(root: &Path, uid: u32, serial: u64, notice: &Notice) -> io::Result<bool> {
    let directory = root.join(uid.to_string());
    fs::create_dir_all(root)?;
    match fs::create_dir(&directory) {
        Ok(()) => {
            fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))?;
            std::os::unix::fs::chown(&directory, Some(uid), None)?;
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    // The owner controls this directory: look at no more than the cap.
    if fs::read_dir(&directory)?.take(notice::MAX_WAITING).count() >= notice::MAX_WAITING {
        return Ok(false);
    }
    let name = format!("{}-{serial}.json", stilra_samba_admin::devices::now());
    // Never over an existing name, and never with a planted symlink's
    // permissions: both are the owner's to place.
    AtomicWrite::new(directory.join(name))
        .exact_mode(0o644)
        .write_numbered(notice.encode().as_bytes())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;
    use stilra_os::file_tree::Stage;

    #[test]
    fn notices_are_capped_and_never_handed_over_by_path() {
        let stage = Stage::with_prefix(Path::new("/tmp"), ".notices-").unwrap();
        let uid = stilra_sys::peercred::effective_uid();
        let notice = Notice::lockout("Anna", "Photos");
        for serial in 0..notice::MAX_WAITING as u64 {
            assert!(leave(stage.path(), uid, serial, &notice).unwrap());
        }
        assert!(!leave(stage.path(), uid, 99, &notice).unwrap());
        let directory = stage.path().join(uid.to_string());
        let meta = fs::metadata(&directory).unwrap();
        assert_eq!((meta.uid(), meta.mode() & 0o777), (uid, 0o700));
        assert_eq!(
            fs::read_dir(&directory).unwrap().count(),
            notice::MAX_WAITING
        );
    }

    #[test]
    fn a_planted_symlink_neither_loses_the_notice_nor_lends_its_permissions() {
        let stage = Stage::with_prefix(Path::new("/tmp"), ".notices-").unwrap();
        let uid = stilra_sys::peercred::effective_uid();
        let directory = stage.path().join(uid.to_string());
        let target = stage.path().join("target");
        fs::write(&target, "mine").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o777)).unwrap();
        fs::create_dir_all(&directory).unwrap();
        let now = stilra_samba_admin::devices::now();
        for at in now.saturating_sub(2)..now + 3 {
            std::os::unix::fs::symlink(&target, directory.join(format!("{at}-1.json"))).unwrap();
        }
        let notice = Notice::lockout("Anna", "Photos");
        assert!(leave(stage.path(), uid, 1, &notice).unwrap());
        assert_eq!(fs::read_to_string(&target).unwrap(), "mine");
        assert_eq!(fs::metadata(&target).unwrap().mode() & 0o777, 0o777);
        let made: Vec<_> = fs::read_dir(&directory)
            .unwrap()
            .flatten()
            .filter(|e| !e.file_type().unwrap().is_symlink())
            .collect();
        assert_eq!(made.len(), 1);
        assert_eq!(made[0].metadata().unwrap().mode() & 0o777, 0o644);
    }
}
