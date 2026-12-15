//! Journal records to lockouts, blocks, bans and notices.
use std::{
    fs::{self, OpenOptions},
    io,
    net::IpAddr,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
};
use stilra_os::AtomicWrite;
use stilra_samba_admin::{DIRECTORY, devices::Device, people, view};
use stilra_share_guard::{
    audit::{self, CheckKind, Event},
    check,
    defense::{Action, Source},
    notice::{self, Notice},
};

use super::{
    names::Ask,
    state::{Guard, Pending, uid_of},
};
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
fn with_lock<T>(write: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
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

    fn person(&self, account: &str) -> Option<&people::Person> {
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
        if let Event::Check {
            kind: CheckKind::NewDevice,
            ..
        } = &event
        {
            self.new_device(&account, source);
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
                self.blocks.extend(devices.iter().map(|d| (*d, now + secs)));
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
            Action::Ban { .. } => self.dirty = true,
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
            Action::Save => {
                let text = self.defense.bans.encode();
                let _ = with_lock(|| match text {
                    Some(text) => AtomicWrite::private(stilra_samba_admin::devices::BANS)
                        .write(text.as_bytes())
                        .and_then(|()| view::publish()),
                    None => Ok(()),
                });
            }
        }
    }

    fn disable(&mut self, account: &str) {
        let _ = tools::output(
            option_env!("STILRA_PDBEDIT"),
            &["-s", SAMBA_CONFIG, "-c", "[DU]", "-u", account],
        );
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

    fn new_device(&mut self, account: &str, source: Source) {
        let Some(person) = self.person(account).cloned() else {
            return;
        };
        let pending = Pending {
            owner: person.owner,
            person: person.name,
            account: account.into(),
            source,
        };
        if matches!(source.device, Device::Mac(_)) {
            let ask = Ask {
                ip: source.ip,
                then: pending,
            };
            if let Err(failed) = self.names.ask(ask) {
                tools::journal(
                    "stilra-share-guard",
                    &format!("no name lookup: {failed}"),
                    &[],
                );
            }
            return;
        }
        self.tell(pending, None);
    }

    /// Names that LAN lookups found, or did not.
    pub fn names_ready(&mut self) -> io::Result<()> {
        for (pending, name) in self.names.answers()? {
            self.tell(pending, name.as_deref());
        }
        Ok(())
    }

    fn tell(&mut self, pending: Pending, announced: Option<&str>) {
        let device = pending.source.device;
        let text = Notice::new_device(
            &pending.person,
            &pending.account,
            device,
            &notice::device_name(device, announced),
            &pending.source.ip.to_string(),
        );
        self.notify(pending.owner, &text);
    }

    /// Leave a notice for the owner's session in a directory only they read.
    fn notify(&mut self, uid: u32, notice: &Notice) {
        let directory = Path::new(notice::DIRECTORY).join(uid.to_string());
        let result = (|| -> io::Result<()> {
            fs::create_dir_all(&directory)?;
            std::os::unix::fs::chown(&directory, Some(uid), None)?;
            fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))?;
            self.notices += 1;
            let path = directory.join(format!(
                "{}-{}.json",
                stilra_samba_admin::devices::now(),
                self.notices
            ));
            AtomicWrite::new(&path)
                .mode(0o600)
                .write(notice.encode().as_bytes())?;
            std::os::unix::fs::chown(&path, Some(uid), None)
        })();
        if result.is_err() {
            tools::journal(
                "stilra-share-guard",
                "couldn't leave a notice for the owner",
                &[],
            );
        }
    }
}
