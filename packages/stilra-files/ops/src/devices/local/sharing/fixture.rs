//! Journey stand-in for Samba and the helper, behind `WM_FILES_TEST_SHARING`.
//! Never compiled into shipped behavior: `test_var!` is `None` there.
use std::{path::Path, sync::Mutex};
use stilra_samba_admin_api::{
    Export, Network,
    pending::{self, Permission},
    people::Person,
    reach::{Kind, Reachable},
};
use stilra_samba_client::safety::{PRIVATE, Unsafe};

use super::folders::{Folder, Keeper};
use super::{Action, Change, Error, Issued, People, Share, Status};
use crate::devices::LocalShare;

static STATE: Mutex<(Option<Export>, Vec<Person>)> = Mutex::new((None, Vec::new()));

/// The journey's home folder, which the stand-in treats as the owner's.
pub(super) fn home() -> Option<std::path::PathBuf> {
    stilra_sys::test_var!("WM_FILES_TEST_SHARING").map(Into::into)
}

/// What the stand-in shares or has invitations for.
pub(super) fn folders() -> Vec<Folder> {
    let Ok(state) = STATE.lock() else {
        return Vec::new();
    };
    let (export, people) = &*state;
    let shared = export.iter().map(|e| Folder {
        name: e.name.clone(),
        path: e.path.clone(),
        keeper: Keeper::Helper,
        people: e.people(),
    });
    let invited = people.iter().filter_map(|p| {
        Some(Folder {
            name: p.name.clone(),
            path: p.pending.as_ref()?.into(),
            keeper: Keeper::Invitation,
            people: vec![p.account.clone()],
        })
    });
    shared.chain(invited).collect()
}

/// As the helper: the share ends, and its people go with it.
pub(super) fn withdraw(path: &Path) -> std::io::Result<()> {
    let mut state = STATE.lock().map_err(|_| std::io::ErrorKind::Other)?;
    let (export, people) = &mut *state;
    if let Some(ended) = export.take_if(|e| e.path.starts_with(path)) {
        people.retain(|p| !ended.people().contains(&p.account));
    }
    people.retain(|p| {
        !p.pending
            .as_ref()
            .is_some_and(|f| Path::new(f).starts_with(path))
    });
    Ok(())
}

pub(super) fn prune() -> std::io::Result<()> {
    let mut state = STATE.lock().map_err(|_| std::io::ErrorKind::Other)?;
    state.0.take_if(|e| !e.path.exists());
    Ok(())
}

/// The stand-in's export as Samba's share listing would show it.
pub(super) fn shares() -> Vec<LocalShare> {
    let Ok(state) = STATE.lock() else {
        return Vec::new();
    };
    state
        .0
        .iter()
        .map(|e| LocalShare {
            name: e.name.clone(),
            path: e.path.clone(),
        })
        .collect()
}

/// A wired home network and a private ZeroTier network, as the guard
/// reports them while something is shared.
fn networks(export: &Export) -> Vec<Reachable> {
    let network = |kind, key: &str, name: &str, address: &str| Reachable {
        kind,
        network: Network::parse(key),
        name: name.into(),
        interface: String::new(),
        addresses: vec![address.parse().expect("address")],
        zerotier_private: (kind == Kind::ZeroTier).then_some(true),
        shares: vec![export.name.clone()],
    };
    vec![
        network(
            Kind::Ethernet,
            "ethernet:0b8e4a3c-5a4f-4d1e-9a51-6f1e2d3c4b5a:02:00:00:00:00:09",
            "Home",
            "192.168.0.146",
        ),
        network(
            Kind::ZeroTier,
            "zerotier:8056c2e21c000001",
            "Friends",
            "10.147.17.5",
        ),
    ]
}

pub(super) fn perform(path: &Path, home: &Path, action: &Action) -> Result<Status, Error> {
    let mut state = STATE.lock().map_err(|_| Error::Failed)?;
    let (export, people) = &mut *state;
    if export.as_ref().is_some_and(|e| e.path != path) {
        *export = None;
    }
    let mut issued = None;
    match action {
        Action::Apply { before, after } if before.as_deref() == export.as_ref() => {
            let mut after = after.as_deref().cloned();
            if let Some(share) = &mut after {
                pending::place(share, people);
            }
            let listed = |p: &Person| after.iter().any(|e| e.people().contains(&p.account));
            for person in people.iter_mut().filter(|p| listed(p)) {
                person.pending = None;
            }
            *export = after;
        }
        Action::People(Change::Permit(account, permission)) => {
            let person = people.iter_mut().find(|p| p.account == *account);
            match person {
                Some(p) if p.pending.is_some() => p.permission = *permission,
                _ => return Err(Error::Changed),
            }
        }
        Action::Apply { .. } => return Err(Error::Changed),
        Action::People(Change::Add(name)) => {
            let account = format!("{}-abcd", name.to_lowercase());
            people.push(Person {
                account: account.clone(),
                name: name.clone(),
                owner: stilra_sys::peercred::effective_uid(),
                uid: 60706 + people.len() as u32,
                disabled: false,
                pending: path.to_str().map(Into::into),
                permission: Permission::View,
            });
            issued = Some(Issued {
                account,
                password: "7Kq4m-Z2xPt-9wAbc-DeFgh".into(),
            });
        }
        Action::People(Change::Forget(account)) => people.retain(|p| p.account != *account),
        _ => {}
    }
    Ok(Status {
        host: "studio".into(),
        current: export.clone().map(Share::Managed),
        owner: "journey".into(),
        accounts: Vec::new(),
        managed: true,
        eligible: true,
        blocked_at: None,
        refusal: refusal(path, home),
        people: People {
            people: people.clone(),
            networks: export.as_ref().map(networks),
            ..People::default()
        },
        issued,
    })
}

/// The helper's key check without its `/home` location rule, which a journey's
/// private home cannot meet.
fn refusal(path: &Path, home: &Path) -> Option<Unsafe> {
    if path == home {
        return Some(Unsafe::Home);
    }
    std::fs::read_dir(path).ok()?.flatten().find_map(|entry| {
        let name = entry.file_name();
        PRIVATE
            .iter()
            .find(|p| name == **p)
            .map(|p| Unsafe::PrivateKeys(p))
    })
}
