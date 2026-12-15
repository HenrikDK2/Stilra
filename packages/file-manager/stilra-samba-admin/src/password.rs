//! Set only the invoking local user's password on a standalone Samba server.

use crate::policy::{command, tool};
use std::{
    fs::File,
    io::{self, Read, Write},
    os::{fd::AsFd, unix::fs::FileTypeExt},
};
use stilra_samba_admin::{CONFIG, Error, account, client_password::MAX_BYTES};
use stilra_sys::{inherit, secret};

struct Line([u8; MAX_BYTES + 2]);

impl Drop for Line {
    fn drop(&mut self) {
        secret::erase(&mut self.0);
    }
}

impl Line {
    fn read(&mut self, mut reader: impl Read) -> Result<&[u8], Error> {
        let mut used = 0;
        while used < self.0.len() {
            let count = reader
                .read(&mut self.0[used..])
                .map_err(|_| Error::Invalid)?;
            if count == 0 {
                break;
            }
            used += count;
        }

        let bytes = self.0[..used].strip_suffix(b"\n").ok_or(Error::Invalid)?;
        if bytes.is_empty()
            || bytes.len() > MAX_BYTES
            || std::str::from_utf8(bytes)
                .map_err(|_| Error::Invalid)?
                .chars()
                .any(char::is_control)
        {
            return Err(Error::Invalid);
        }
        Ok(bytes)
    }
}

fn pipe() -> io::Result<File> {
    let file = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    if !file.metadata()?.file_type().is_fifo() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    inherit::nonblocking(&file)?;
    Ok(file)
}

fn standalone(mut parameter: impl FnMut(&str) -> Result<String, Error>) -> Result<(), Error> {
    for (name, value) in [
        ("security", "user"),
        ("domain logons", "no"),
        ("passdb backend", "tdbsam"),
        ("unix password sync", "no"),
        ("username map", ""),
        ("username map script", ""),
        ("check password script", ""),
    ] {
        if !parameter(name)?.trim().eq_ignore_ascii_case(value) {
            return Err(Error::Unavailable);
        }
    }

    match parameter("server role")?
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "standalone server" | "auto" => Ok(()),
        _ => Err(Error::Unavailable),
    }
}

fn exists(list: &str, login: &str, caller: u32) -> Result<bool, Error> {
    let mut found = false;
    for line in list.lines() {
        let mut fields = line.splitn(3, ':');
        let name = fields.next().ok_or(Error::Invalid)?;
        let uid = fields
            .next()
            .and_then(|id| id.parse::<u32>().ok())
            .ok_or(Error::Invalid)?;
        if name.is_empty() || fields.next().is_none() {
            return Err(Error::Invalid);
        }
        if name.eq_ignore_ascii_case(login) || uid == caller {
            if found || name != login || uid != caller {
                return Err(Error::Denied);
            }
            found = true;
        }
    }
    Ok(found)
}

fn enabled(detail: &str, login: &str) -> bool {
    let mut rows = detail.lines();
    let mut field = |key| rows.next()?.strip_prefix(key).map(str::trim);
    if field("Unix username:") != Some(login)
        || !field("NT username:").is_some_and(|name| name.is_empty() || name == login)
    {
        return false;
    }
    let Some(flags) = field("Account Flags:").and_then(|s| s.strip_prefix('[')?.strip_suffix(']'))
    else {
        return false;
    };
    flags.contains('U') && flags.chars().all(|c| matches!(c, 'U' | 'X' | ' '))
}

pub(super) fn replacement(input: impl Read) -> Result<io::PipeReader, Error> {
    let mut line = Line([0; MAX_BYTES + 2]);
    let password = line.read(input)?;
    let (reader, mut writer) = io::pipe().map_err(|_| Error::Failed)?;
    for _ in 0..2 {
        writer
            .write_all(password)
            .and_then(|()| writer.write_all(b"\n"))
            .map_err(|_| Error::Failed)?;
    }
    Ok(reader)
}

pub(super) fn run(caller: u32, args: &[String]) -> Result<(), Error> {
    if !args.is_empty() {
        return Err(Error::Invalid);
    }
    let (login, _) = account(caller).map_err(|_| Error::Denied)?;
    secret::disable_dumps().map_err(|_| Error::Failed)?;
    standalone(|key| {
        tool(
            option_env!("STILRA_TESTPARM"),
            &["-s", &format!("--parameter-name={key}"), CONFIG],
        )
    })?;
    let query = |args: &[&str]| tool(option_env!("STILRA_PDBEDIT"), args);
    let found = exists(&query(&["-s", CONFIG, "-L"])?, &login, caller)?;
    if found && !enabled(&query(&["-s", CONFIG, "-L", "-v", "-u", &login])?, &login) {
        return Err(Error::Denied);
    }
    let mut change = command(option_env!("STILRA_SMBPASSWD"))?;
    change.args(["-c", CONFIG, "-s"]);
    if !found {
        change.arg("-a");
    }
    change
        .arg(&login)
        .stdin(replacement(pipe().map_err(|_| Error::Invalid)?)?);
    let status = change.status().map_err(|_| Error::Failed)?;
    if status.success() {
        Ok(())
    } else {
        Err(Error::Failed)
    }
}

#[cfg(test)]
mod tests;
