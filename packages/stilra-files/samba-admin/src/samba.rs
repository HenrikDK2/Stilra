//! Samba password entries of share-only accounts. The password reaches
//! `smbpasswd -s` through a pipe, never argv.
use crate::tools::{command, run, tool};
use stilra_samba_admin::{CONFIG, Error, people};

fn smbpasswd_args(account: &str, create: bool) -> Vec<&str> {
    let mut args = vec!["-c", CONFIG, "-s"];
    if create {
        args.push("-a");
    }
    args.push(account);
    args
}

fn pdbedit_args<'a>(account: &'a str, flags: &'a str) -> [&'a str; 6] {
    ["-s", CONFIG, "-c", flags, "-u", account]
}

/// `line` is the password and its newline. `create` adds the account
/// disabled; a share's change enables it.
pub(super) fn set_password(account: &str, create: bool, line: &[u8]) -> Result<(), Error> {
    let input = crate::password::replacement(line).inspect_err(|_| {
        eprintln!("stilra-samba-admin: preparing the password for smbpasswd failed");
    })?;
    let mut change = command(option_env!("STILRA_SMBPASSWD"))?;
    change.args(smbpasswd_args(account, create)).stdin(input);
    let step = if create {
        "add the Samba account"
    } else {
        "set the Samba password"
    };
    run(step, change)?;
    if create {
        flags("disable the new account", account, people::DISABLE)?;
    }
    Ok(())
}

pub(super) fn flags(step: &str, account: &str, flags: &str) -> Result<(), Error> {
    tool(
        step,
        option_env!("STILRA_PDBEDIT"),
        &pdbedit_args(account, flags),
    )?;
    tool(
        "reset the bad password count",
        option_env!("STILRA_PDBEDIT"),
        &["-s", CONFIG, "-z", "-u", account],
    )
    .map(drop)
}

/// An account Samba doesn't have counts as deleted.
pub(super) fn delete(account: &str) -> Result<(), Error> {
    let deleted = tool(
        "delete the Samba account",
        option_env!("STILRA_SMBPASSWD"),
        &["-c", CONFIG, "-x", account],
    );
    if deleted.is_ok() {
        return Ok(());
    }
    let accounts = tool(
        "list the Samba accounts",
        option_env!("STILRA_PDBEDIT"),
        &["-s", CONFIG, "-L"],
    )?;
    if lists(&accounts, account) {
        Err(Error::Failed)
    } else {
        Ok(())
    }
}

/// `pdbedit -L` prints `NAME:UID:FULL NAME` per account.
fn lists(accounts: &str, account: &str) -> bool {
    accounts
        .lines()
        .any(|line| line.split(':').next() == Some(account))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn smbpasswd_reads_the_password_twice_from_stdin_and_never_from_argv() {
        let create = smbpasswd_args("anna-k3x", true);
        assert_eq!(create, ["-c", CONFIG, "-s", "-a", "anna-k3x"]);
        assert_eq!(
            smbpasswd_args("anna-k3x", false),
            ["-c", CONFIG, "-s", "anna-k3x"]
        );
        let mut stdin = String::new();
        crate::password::replacement(&b"abcde-fghjk\n"[..])
            .unwrap()
            .read_to_string(&mut stdin)
            .unwrap();
        assert_eq!(stdin, "abcde-fghjk\nabcde-fghjk\n");
        assert!(!create.iter().any(|arg| arg.contains("abcde")));
    }

    #[test]
    fn a_deleted_account_is_told_from_one_that_could_not_be_deleted() {
        let accounts = "anna-k3x:60706:\nbob-2222:4294967295:\n";
        assert!(lists(accounts, "anna-k3x") && lists(accounts, "bob-2222"));
        assert!(!lists(accounts, "anna-k3") && !lists("", "anna-k3x"));
    }

    #[test]
    fn pdbedit_sets_only_flags_it_accepts() {
        // pdbedit refuses anything outside [NDHLX], including U.
        for flags in [people::DISABLE, people::ENABLE] {
            let args = pdbedit_args("anna-k3x", flags);
            assert_eq!(args, ["-s", CONFIG, "-c", flags, "-u", "anna-k3x"]);
            let inner = flags.strip_prefix('[').and_then(|f| f.strip_suffix(']'));
            assert!(inner.unwrap().chars().all(|c| "NDHLX".contains(c)));
        }
        assert_eq!(people::DISABLE, "[D]");
    }
}
