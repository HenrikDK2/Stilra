//! Share-only accounts: a systemd user record, a Samba password entry and a
//! row in people.json. Only the inviting owner can change a person.
use crate::policy::{command, tool};
use std::{
    fs::{self, File},
    io::{self, Write},
    os::{fd::AsFd, unix::fs::FileTypeExt},
    path::{Path, PathBuf},
    process::Stdio,
};
use stilra_os::AtomicWrite;
use stilra_samba_admin::{
    CONFIG, Error, exports,
    people::{self, Person, UIDS},
};
use stilra_sys::secret;

const USERDB: &str = "/etc/userdb";

fn record(name: &str) -> PathBuf {
    Path::new(USERDB).join(format!("{name}.user"))
}

fn load() -> Result<Vec<Person>, Error> {
    stilra_samba_admin::people().map_err(|_| Error::Unavailable)
}

fn save(list: &[Person]) -> Result<(), Error> {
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
            _ => return Err(Error::Failed),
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
    stilra_os::random::bytes().map_err(|_| Error::Failed)
}

/// `create` adds a disabled Samba account; a share's change enables it.
fn set_password(account: &str, create: bool, out: &mut File) -> Result<(), Error> {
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
    let result = (|| {
        let input = crate::password::replacement(line.as_slice())?;
        let mut change = command(option_env!("STILRA_SMBPASSWD"))?;
        change.args(["-c", CONFIG, "-s"]);
        if create {
            change.arg("-a");
        }
        change.arg(account).stdin(input).stdout(Stdio::null());
        if !change.status().map_err(|_| Error::Failed)?.success() {
            return Err(Error::Failed);
        }
        if create {
            flags(account, "[DU]")?;
        }
        out.write_all(&line).map_err(|_| Error::Failed)
    })();
    secret::erase(&mut line);
    result
}

fn flags(account: &str, flags: &str) -> Result<(), Error> {
    tool(
        option_env!("STILRA_PDBEDIT"),
        &["-s", CONFIG, "-c", flags, "-u", account],
    )?;
    tool(
        option_env!("STILRA_PDBEDIT"),
        &["-s", CONFIG, "-z", "-u", account],
    )
    .map(drop)
}

/// `add NAME FOLDER`: prints the account name and its password on stdout.
/// The person waits for FOLDER: Samba refuses them until a share lists them.
pub(super) fn add(owner: u32, args: &[String]) -> Result<(), Error> {
    let [display, folder] = args else {
        return Err(Error::Invalid);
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
            .find(|uid| !taken.contains(uid))
            .ok_or(Error::Conflict)?;
        if !list.iter().any(|p| p.account == account) && unused(&account, uid)? {
            chosen = Some((account, uid));
            break;
        }
    }
    let (account, uid) = chosen.ok_or(Error::Conflict)?;
    let person = Person {
        account,
        name: display.clone(),
        owner,
        uid,
        disabled: false,
        pending: Some(folder.clone()),
    };
    let shell = "/run/current-system/sw/bin/nologin";
    AtomicWrite::new(record(&person.account))
        .mode(0o644)
        .write(person.user_record(gid, shell).as_bytes())
        .map_err(|_| Error::Failed)?;
    let link = Path::new(USERDB).join(format!("{uid}.user"));
    let _ = fs::remove_file(&link);
    std::os::unix::fs::symlink(format!("{}.user", person.account), &link)
        .map_err(|_| Error::Failed)?;
    list.push(person.clone());
    save(&list)?;
    stilra_samba_admin::view::publish().map_err(|_| Error::Failed)?;
    writeln!(out, "{}", person.account).map_err(|_| Error::Failed)?;
    set_password(&person.account, true, &mut out)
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
    flags(account, "[U]")?;
    list[index].disabled = false;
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
            flags(&person.account, "[U]")?;
            person.pending = None;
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
    let _ = tool(
        option_env!("STILRA_SMBPASSWD"),
        &["-c", CONFIG, "-x", account],
    );
    let uid = list[index].uid;
    for path in [
        record(account),
        Path::new(USERDB).join(format!("{uid}.user")),
    ] {
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Err(Error::Failed),
        }
    }
    list.remove(index);
    save(&list)?;
    crate::access::forget(account)
}
