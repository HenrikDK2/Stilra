//! Local account names and login UID limits.

use std::{fs, io};

/// Local passwd entries and the UID interval for interactive accounts.
///
/// ```no_run
/// let accounts = stilra_login::Accounts::local()?;
/// for user in accounts.users() { println!("{user}"); }
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct Accounts {
    passwd: String,
    minimum: u32,
    maximum: u32,
}

impl Accounts {
    pub fn local() -> io::Result<Self> {
        let limits = fs::read_to_string("/etc/login.defs").unwrap_or_default();
        let limit = |name| {
            limits.lines().find_map(|line| {
                let mut words = line.split_whitespace();

                if words.next()? != name {
                    return None;
                }

                words.next()?.parse().ok()
            })
        };

        Ok(Self {
            passwd: fs::read_to_string("/etc/passwd")?,
            minimum: limit("UID_MIN").unwrap_or(1000).max(1),
            maximum: limit("UID_MAX").unwrap_or(60000),
        })
    }

    /// UID recorded in the local passwd file, including service accounts.
    pub fn uid(&self, user: &str) -> Option<u32> {
        self.fields(user)?.nth(1)?.parse().ok()
    }

    pub fn users(&self) -> impl Iterator<Item = &str> {
        self.passwd.lines().filter_map(|line| {
            let mut fields = line.split(':');
            let name = fields.next()?;
            let uid = fields.nth(1)?.parse().ok()?;

            (!name.is_empty() && (self.minimum..=self.maximum).contains(&uid)).then_some(name)
        })
    }

    /// Home directory recorded for a local account.
    pub fn home(&self, user: &str) -> Option<&std::path::Path> {
        let home = self.fields(user)?.nth(4)?;
        let path = std::path::Path::new(home);

        path.is_absolute().then_some(path)
    }

    /// Login shell for a local account, when passwd records an absolute path.
    ///
    /// ```no_run
    /// let accounts = stilra_login::Accounts::local()?;
    /// let shell = accounts.shell("alice");
    /// # Ok::<(), std::io::Error>(())
    /// ```
    pub fn shell(&self, user: &str) -> Option<&std::path::Path> {
        let shell = std::path::Path::new(self.fields(user)?.nth(5)?);

        shell.is_absolute().then_some(shell)
    }

    fn fields(&self, user: &str) -> Option<impl Iterator<Item = &str>> {
        self.passwd.lines().find_map(|line| {
            let mut fields = line.split(':');

            (fields.next()? == user).then_some(fields)
        })
    }

    pub fn display_name(&self, user: &str) -> Option<&str> {
        let name = self.fields(user)?.nth(3)?.split(',').next()?.trim();

        (!name.is_empty()).then_some(name)
    }
}
