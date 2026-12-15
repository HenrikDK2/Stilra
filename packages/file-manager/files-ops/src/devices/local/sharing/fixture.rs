//! Journey stand-in for Samba and the helper, behind `WM_FILES_TEST_SHARING`.
//! Never compiled into shipped behavior: `test_var!` is `None` there.
use std::{path::Path, sync::Mutex};
use stilra_samba_admin::{
    Export,
    people::Person,
    safety::{PRIVATE, Unsafe},
};

use super::{Action, Change, Error, Issued, People, Share, Status};

static STATE: Mutex<(Option<Export>, Vec<Person>)> = Mutex::new((None, Vec::new()));

/// The journey's home folder, which the stand-in treats as the owner's.
pub(super) fn home() -> Option<std::path::PathBuf> {
    stilra_sys::test_var!("WM_FILES_TEST_SHARING").map(Into::into)
}

pub(super) fn perform(path: &Path, home: &Path, action: &Action) -> Result<Status, Error> {
    let mut state = STATE.lock().map_err(|_| Error::Failed)?;
    let (export, people) = &mut *state;
    if export.as_ref().is_some_and(|e| e.path != path) {
        *export = None;
    }
    let mut issued = None;
    match action {
        Action::Apply { before, after } if before == export => export.clone_from(after),
        Action::Apply { .. } => return Err(Error::Changed),
        Action::People(Change::Add(name)) => {
            let account = format!("{}-abcd", name.to_lowercase());
            people.push(Person {
                account: account.clone(),
                name: name.clone(),
                owner: stilra_sys::peercred::effective_uid(),
                uid: 60706 + people.len() as u32,
                disabled: false,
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
