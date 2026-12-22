//! Per-operation polkit entry point. The caller cannot supply a configuration,
//! program, identity or alternate state directory.
#![forbid(unsafe_code)]
mod access;
mod current;
mod inspect;
mod password;
mod person;
mod policy;
mod reconcile;
mod samba;
mod sessions;
mod state;
mod tools;
mod units;
mod withdraw;

use std::{env, fs, process::ExitCode};
use stilra_samba_admin::{Change, Error, account, installed};
use stilra_sys::peercred::effective_uid;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => ExitCode::from(error.code()),
    }
}

fn run() -> Result<(), Error> {
    if effective_uid() != 0 {
        return Err(Error::Denied);
    }
    let mut words = env::args_os().skip(1);
    if let Some(root_job) = words.next().and_then(|w| w.into_string().ok())
        && matches!(root_job.as_str(), "reconcile" | "publish")
    {
        // Systemd's own jobs: root without pkexec, and nothing else.
        if words.next().is_some() || env::var_os("PKEXEC_UID").is_some() {
            return Err(Error::Denied);
        }
        check_installation()?;
        return match root_job.as_str() {
            "reconcile" => reconcile::reconcile(),
            _ => reconcile::republish(),
        };
    }
    let uid = env::var("PKEXEC_UID")
        .ok()
        .and_then(|v| v.parse().ok())
        .ok_or(Error::Denied)?;
    let (login, home) = account(uid).map_err(|_| Error::Denied)?;
    let args: Vec<_> = env::args_os()
        .skip(1)
        .take(13)
        .map(|s| s.into_string().map_err(|_| Error::Invalid))
        .collect::<Result<_, _>>()?;
    let (operation, rest) = args.split_first().ok_or(Error::Invalid)?;
    if operation == "restrict"
        && matches!(rest.first().map(String::as_str), Some("withdraw" | "prune"))
    {
        check_program()?;
        let _lock = state::wait_for_lock()?;
        return withdraw::run(uid, &login, &home, rest);
    }
    check_installation()?;
    // Read-only: no lock, no state.
    if operation == "inspect" {
        return inspect::run(rest);
    }
    let _lock = state::lock()?;
    match operation.as_str() {
        "change" => state::apply(uid, &Change::parse(&login, rest)?).and_then(|()| publish()),
        "retry" if rest.is_empty() => reconcile::retry(uid),
        // Only systemd runs these, as root without pkexec (handled above).
        "reconcile" | "publish" => Err(Error::Denied),
        // Publishes before the password leaves on stdout.
        "add" => person::add(uid, rest),
        "renew" => person::renew(uid, rest),
        "enable" => person::enable(uid, rest).and_then(|()| publish()),
        "permit" => person::permit(uid, rest).and_then(|()| publish()),
        "restrict" => access::restrict(uid, rest).and_then(|()| publish()),
        other => access::grant(uid, other, rest).and_then(|()| publish()),
    }
}

/// Every owner's readable view follows the root-only state.
fn publish() -> Result<(), Error> {
    stilra_samba_admin::view::publish().map_err(|_| Error::Failed)
}

fn check_installation() -> Result<(), Error> {
    check_program()?;
    policy::configured()
}

fn check_program() -> Result<(), Error> {
    let running = env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|_| Error::Unavailable)?;
    if running != installed().map_err(|_| Error::Unavailable)? {
        return Err(Error::Unavailable);
    }
    Ok(())
}
