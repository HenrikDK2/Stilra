//! Last authenticated account and installed session choices for this greeter.

use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

use stilra_os_api::{AtomicWrite, xdg};

const LIMIT: u64 = 256 * 1024;

#[derive(Default)]
pub(super) struct Remember {
    path: Option<PathBuf>,
    last: String,
    sessions: BTreeMap<String, String>,
}

impl Remember {
    pub fn load() -> Self {
        let path = xdg::state_home()
            .filter(|root| root.is_absolute())
            .map(|root| root.join("stilra/greeter"));
        let (last, sessions) = path.as_deref().map(read).unwrap_or_default();

        Self {
            path,
            last,
            sessions,
        }
    }

    pub fn last(&self) -> &str {
        &self.last
    }

    pub fn session(&self, user: &str) -> Option<&str> {
        self.sessions.get(user).map(String::as_str)
    }

    pub fn save(&self, user: &str, session: &str) {
        let Some(path) = &self.path else {
            return;
        };

        if [user, session]
            .into_iter()
            .any(|value| value.contains(['\n', '\r', '\t']))
        {
            return;
        }

        if let Err(error) = write(path, user, session) {
            stilra_log::warn!(
                "app",
                "stilra-greeter: could not remember account and session: {error}"
            );
        }
    }
}

fn read(path: &Path) -> (String, BTreeMap<String, String>) {
    let mut text = String::new();

    if let Ok(file) = File::open(path)
        && file.take(LIMIT + 1).read_to_string(&mut text).is_ok()
        && text.len() as u64 <= LIMIT
    {
        let mut lines = text.lines();
        let last = lines.next().unwrap_or_default().into();
        let sessions = lines
            .filter_map(|line| line.split_once('\t'))
            .map(|(user, session)| (user.into(), session.into()))
            .collect();
        return (last, sessions);
    }

    (String::new(), BTreeMap::new())
}

fn write(path: &Path, user: &str, session: &str) -> io::Result<()> {
    fs::create_dir_all(path.parent().expect("state file has a parent"))?;
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path.with_extension("lock"))?;
    lock.lock()?;
    let (_, mut sessions) = read(path);
    sessions.insert(user.into(), session.into());

    AtomicWrite::private(path).write_with(|file| {
        writeln!(file, "{user}")?;

        for (name, id) in &sessions {
            writeln!(file, "{name}\t{id}")?;
        }

        Ok(())
    })
}
