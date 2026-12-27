//! Under which names applications played, so that a silent one can be addressed. The sound
//! server keeps their levels.
//!
//! One line per application in `$XDG_STATE_HOME/stilra/panel-sound`: its names, program and
//! entry. Nothing about what was played and no levels. The least recently played
//! application leaves when the list is full.

use std::{
    fs::File,
    io::{self, Read},
    path::PathBuf,
};
use stilra_os_api::{AtomicWrite, xdg};
use stilra_pulse::Identity;

const MAX_APPS: usize = 64;
const MAX_BYTES: u64 = 64 * 1024;

/// Most recently played first.
#[derive(Default)]
pub(super) struct Memory {
    path: Option<PathBuf>,
    /// Names, program and entry; no process or client.
    pub apps: Vec<Identity>,
    changed: bool,
}

impl Memory {
    pub fn load() -> Self {
        let path = xdg::state_home()
            .filter(|root| root.is_absolute())
            .map(|root| root.join("stilra/panel-sound"));

        Self::at(path)
    }

    pub fn at(path: Option<PathBuf>) -> Self {
        let apps = path.as_ref().and_then(|path| match read(path) {
            Ok(apps) => Some(apps),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                stilra_log::warn!("app", "could not read sound apps: {error}");
                None
            }
        });

        Self {
            path,
            apps: apps.unwrap_or_default(),
            changed: false,
        }
    }

    /// Notes an application when a stream of it appears. True for one that was not known.
    pub fn learn(&mut self, app: &Identity) -> bool {
        if app.entry.is_none() {
            return false;
        }

        let known = Identity {
            pid: None,
            client: None,
            role: None,
            ..app.clone()
        };
        // Apps that share a name also share the entry; their programs differ.
        let place = self
            .apps
            .iter()
            .position(|other| other.entry == known.entry && other.binary == known.binary);

        match place {
            Some(0) if self.apps[0] == known => return false,
            Some(place) => {
                self.apps.remove(place);
            }
            None => self.apps.truncate(MAX_APPS - 1),
        }
        self.apps.insert(0, known);
        self.changed = true;

        place.is_none()
    }

    /// Whether programs other than the one of `app` play under the same entry.
    pub fn shared(&self, app: &Identity) -> bool {
        self.apps
            .iter()
            .any(|known| known.entry == app.entry && known.binary != app.binary)
    }

    /// Writes once for any number of changes.
    pub fn save(&mut self) {
        if !std::mem::take(&mut self.changed) {
            return;
        }

        if let Some(path) = &self.path
            && let Err(error) = write(path, &self.apps)
        {
            self.changed = true;
            stilra_log::warn!("app", "could not remember sound apps: {error}");
        }
    }
}

fn read(path: &PathBuf) -> io::Result<Vec<Identity>> {
    let mut bytes = vec![];
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        let end = bytes[..MAX_BYTES as usize]
            .iter()
            .rposition(|b| *b == b'\n')
            .unwrap_or(0);
        bytes.truncate(end);
    }

    Ok(bytes
        .split(|b| *b == b'\n')
        .filter_map(|line| parse(std::str::from_utf8(line).ok()?))
        .take(MAX_APPS)
        .collect())
}

fn parse(line: &str) -> Option<Identity> {
    let mut fields = line.split('\t');
    let mut text = || {
        fields
            .next()
            .map(|field| (!field.is_empty()).then(|| field.to_owned()))
    };
    let (entry, name, id, binary, icon) = (text()?, text()?, text()?, text()?, text()?);

    (entry.is_some() && fields.next().is_none()).then(|| Identity {
        entry,
        name,
        id,
        binary,
        icon,
        ..Identity::default()
    })
}

fn write(path: &PathBuf, apps: &[Identity]) -> io::Result<()> {
    let mut text = String::new();

    for app in apps {
        // Names hold no control characters, so a tab separates them.
        let names = [&app.entry, &app.name, &app.id, &app.binary, &app.icon];
        let names = names.map(|name| name.as_deref().unwrap_or_default());
        let record = names.join("\t");
        if text.len() + record.len() + 1 > MAX_BYTES as usize {
            break;
        }

        text.push_str(&record);
        text.push('\n');
    }

    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }

    // Cheap to learn again, so the panel does not wait for the disk.
    AtomicWrite::new(path)
        .mode(0o600)
        .without_sync()
        .write(text.as_bytes())
}

#[cfg(test)]
mod tests;
