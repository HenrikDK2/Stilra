//! Share-only accounts: a systemd user record, a Samba password entry and a
//! row in people.json. Only the inviting owner can change a person.
use crate::{samba, tools::command};
use std::{
    fs::{self, File},
    io::{self, Write},
    os::{fd::AsFd, unix::fs::FileTypeExt},
    path::{Path, PathBuf},
};
use stilra_os_api::AtomicWrite;
use stilra_samba_admin::{
    Error, exports,
    people::{self, Permission, Person, UIDS},
};
use stilra_sys::secret;

const USERDB: &str = "/etc/userdb";

fn record(name: &str) -> PathBuf {
    Path::new(USERDB).join(format!("{name}.user"))
}

pub(super) fn load() -> Result<Vec<Person>, Error> {
    stilra_samba_admin::people().map_err(|_| Error::Unavailable)
}

pub(super) fn save(list: &[Person]) -> Result<(), Error> {
    let text = people::encode(list).ok_or(Error::Invalid)?;
    AtomicWrite::private(people::PEOPLE)
        .write(text.as_bytes())
        .map_err(|_| Error::Failed)
}

fn owned(list: &[Person], owner: u32, account: &str) -> Result<usize, Error> {
    list.iter()
        .position(|p| p.account == account && p.owner == owner)
        .ok_or(Error::Denied)
}

/// Neither the name nor the UID may resolve anywhere in NSS.
fn unused(name: &str, uid: u32) -> Result<bool, Error> {
    for key in [name.to_owned(), uid.to_string()] {
        let mut getent = command(option_env!("STILRA_GETENT"))?;
        let status = getent
            .args(["passwd", &key])
            .status()
            .map_err(|_| Error::Failed)?;
        match status.code() {
            Some(2) => {}
            Some(0) => return Ok(false),
            _ => {
                eprintln!("stilra-samba-admin: getent passwd {key} failed: {status}");
                return Err(Error::Failed);
            }
        }
    }
    Ok(!record(name).exists())
}

fn group() -> Result<u32, Error> {
    let text = fs::read_to_string("/etc/group").map_err(|_| Error::Unavailable)?;
    text.lines()
        .find_map(|line| {
            let mut fields = line.split(':');
            (fields.next()? == "stilra-share").then(|| fields.nth(1)?.parse().ok())?
        })
        .ok_or(Error::Unavailable)
}

/// The generated password goes to the caller through a pipe, never argv.
fn stdout_pipe() -> Result<File, Error> {
    let file = File::from(
        io::stdout()
            .as_fd()
            .try_clone_to_owned()
            .map_err(|_| Error::Invalid)?,
    );
    let fifo = file.metadata().is_ok_and(|m| m.file_type().is_fifo());
    fifo.then_some(file).ok_or(Error::Invalid)
}

fn random_bytes<const N: usize>() -> Result<[u8; N], Error> {
    stilra_os_api::random::bytes().map_err(|_| Error::Failed)
}

fn generate_password() -> Result<Vec<u8>, Error> {
    let mut pool = Vec::new();
    let mut failed = false;
    let mut text = people::password(|| {
        if pool.is_empty() {
            match random_bytes::<64>() {
                Ok(bytes) => pool.extend(bytes),
                Err(_) => failed = true,
            }
        }
        pool.pop().unwrap_or(0)
    });
    if failed {
        return Err(Error::Failed);
    }
    let mut line = std::mem::take(&mut text).into_bytes();
    line.push(b'\n');
    Ok(line)
}

/// `create` adds a disabled Samba account; a share's change enables it.
fn set_password(account: &str, create: bool, out: &mut File) -> Result<(), Error> {
    let mut line = generate_password()?;
    let result = samba::set_password(account, create, &line).and_then(|()| {
        out.write_all(&line).map_err(|error| {
            eprintln!("stilra-samba-admin: handing over the password failed: {error}");
            Error::Failed
        })
    });
    secret::erase(&mut line);
    result
}

mod commit;
use commit::{AddOps, commit_add};

/// `add NAME FOLDER [view|edit]`: prints the account name and its password
/// on stdout. The person waits for FOLDER: Samba refuses them until a share
/// lists them, and a share of FOLDER gives them the chosen permission.
pub(super) fn add(owner: u32, args: &[String]) -> Result<(), Error> {
    let (display, folder, permission) = match args {
        [display, folder] => (display, folder, Permission::View),
        [display, folder, permission] => (
            display,
            folder,
            Permission::parse(permission).ok_or(Error::Invalid)?,
        ),
        _ => return Err(Error::Invalid),
    };
    let (_, home) = stilra_samba_admin::account(owner).map_err(|_| Error::Denied)?;
    if !people::display_name(display)
        || !people::folder_path(folder)
        || !Path::new(folder).starts_with(&home)
    {
        return Err(Error::Invalid);
    }
    let mut out = stdout_pipe()?;
    secret::disable_dumps().map_err(|_| Error::Failed)?;
    let mut list = load()?;
    if list.len() >= people::MAX_PEOPLE {
        return Err(Error::Conflict);
    }
    let gid = group()?;
    let taken: Vec<_> = list.iter().map(|p| p.uid).collect();
    let mut chosen = None;
    for _ in 0..16 {
        let account = people::account_name(display, &random_bytes()?);
        let span = UIDS.end() - UIDS.start() + 1;
        let seed = u32::from_ne_bytes(random_bytes()?) % span;
        let uid = (0..span)
            .map(|step| UIDS.start() + (seed + step) % span)
            // perf-ok: small bounded `taken`; linear scan beats building an index
            .find(|uid| !taken.contains(uid))
            .ok_or(Error::Conflict)?;
        if !list.iter().any(|p| p.account == account) && unused(&account, uid)? {
            chosen = Some((account, uid));
            break;
        }
    }
    let (account, uid) = chosen.ok_or(Error::Conflict)?;
    let mut line = generate_password()?;
    let person = Person {
        account,
        name: display.clone(),
        owner,
        uid,
        disabled: false,
        pending: Some(folder.clone()),
        permission,
    };
    let mut add_samba = |acct: &str, pw: &[u8]| samba::set_password(acct, true, pw);
    let mut delete_samba = |acct: &str| {
        let _ = samba::delete(acct);
    };
    let mut save_people = |people: &[Person]| save(people);
    let mut publish_view = || stilra_samba_admin::view::publish().map_err(|_| Error::Failed);
    let mut ops = AddOps {
        userdb: Path::new(USERDB),
        add_samba: &mut add_samba,
        delete_samba: &mut delete_samba,
        save_people: &mut save_people,
        publish_view: &mut publish_view,
        out: &mut out,
    };
    let result = commit_add(&mut list, person, gid, &line, &mut ops);
    secret::erase(&mut line);
    result
}

/// `password ACCOUNT`: a new password, printed once.
pub(super) fn renew(owner: u32, args: &[String]) -> Result<(), Error> {
    let [account] = args else {
        return Err(Error::Invalid);
    };
    let mut out = stdout_pipe()?;
    secret::disable_dumps().map_err(|_| Error::Failed)?;
    owned(&load()?, owner, account)?;
    set_password(account, false, &mut out)
}

/// `enable ACCOUNT`: lift a lockout or a ban-time disable.
pub(super) fn enable(owner: u32, args: &[String]) -> Result<(), Error> {
    let [account] = args else {
        return Err(Error::Invalid);
    };
    let mut list = load()?;
    let index = owned(&list, owner, account)?;
    if list[index].pending.is_some() {
        return Err(Error::Invalid);
    }
    samba::flags("enable the account", account, people::ENABLE)?;
    list[index].disabled = false;
    save(&list)
}

/// `permit ACCOUNT view|edit`: what a pending person gets once shared.
pub(super) fn permit(owner: u32, args: &[String]) -> Result<(), Error> {
    let [account, permission] = args else {
        return Err(Error::Invalid);
    };
    let permission = Permission::parse(permission).ok_or(Error::Invalid)?;
    let mut list = load()?;
    let index = owned(&list, owner, account)?;
    if list[index].pending.is_none() {
        return Err(Error::Invalid);
    }
    list[index].permission = permission;
    save(&list)
}

/// After a change: people a share of `owner` now lists stop waiting.
pub(super) fn activate(owner: u32, shares: &[stilra_samba_admin::Export]) -> Result<(), Error> {
    let mut list = load()?;
    let mut changed = false;
    for person in list
        .iter_mut()
        .filter(|p| p.owner == owner && p.pending.is_some())
    {
        if shares.iter().any(|s| s.people().contains(&person.account)) {
            samba::flags(
                "enable the invited account",
                &person.account,
                people::ENABLE,
            )?;
            person.pending = None;
            person.permission = Permission::View;
            changed = true;
        }
    }
    if changed {
        save(&list)?;
        stilra_samba_admin::view::publish().map_err(|_| Error::Failed)?;
    }
    Ok(())
}

/// `restrict remove ACCOUNT`: only once no share lists the person.
pub(super) fn remove(owner: u32, account: &str) -> Result<(), Error> {
    let mut list = load()?;
    let index = owned(&list, owner, account)?;
    let shares = exports().map_err(|_| Error::Unavailable)?;
    if shares
        .iter()
        .any(|s| s.people().iter().any(|p| p == account))
    {
        return Err(Error::Conflict);
    }
    erase(&list[index])?;
    list.remove(index);
    save(&list)
}

/// Remove a person's Samba password, user records and devices. Whatever is
/// already gone is fine, so a removal that failed halfway can run again.
pub(super) fn erase(person: &Person) -> Result<(), Error> {
    samba::delete(&person.account)?;
    for path in [
        record(&person.account),
        Path::new(USERDB).join(format!("{}.user", person.uid)),
    ] {
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Err(Error::Failed),
        }
    }
    crate::access::forget(&person.account)
}
