//! What the panel remembers about applications that played, so that a silent one shows the
//! level it will start with. PipeWire offers no way to ask for it.
//!
//! One line per application in `$XDG_STATE_HOME/stilra/panel-sound`: the names under which it
//! played and its last level. Nothing about what was played. The least recently played
//! application leaves when the list is full.

use std::{
    fs::File,
    io::{self, Read},
    path::PathBuf,
};
use stilra_os::{AtomicWrite, xdg};
use stilra_pulse::Identity;

const MAX_APPS: usize = 64;
const MAX_CHANNELS: usize = 8;
const MAX_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Known {
    /// Names, program and entry of its streams; no process or client.
    pub app: Identity,
    pub volume: Vec<u32>,
    pub muted: bool,
}

/// Most recently played first.
#[derive(Default)]
pub(super) struct Memory {
    path: Option<PathBuf>,
    pub apps: Vec<Known>,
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
        let apps = path.as_ref().and_then(|path| read(path).ok());

        Self {
            path,
            apps: apps.unwrap_or_default(),
            changed: false,
        }
    }

    /// Notes the level of a playing stream; `fresh` on its first sight. True for an
    /// application that was not known before.
    pub fn learn(&mut self, app: &Identity, volume: &[u32], muted: bool, fresh: bool) -> bool {
        if app.entry.is_none() {
            return false;
        }

        let known = Known {
            app: Identity {
                pid: None,
                client: None,
                role: None,
                ..app.clone()
            },
            volume: volume.iter().copied().take(MAX_CHANNELS).collect(),
            muted,
        };
        // Apps that share a name also share the entry; their programs differ.
        let place = self.apps.iter().position(|other| {
            other.app.entry == known.app.entry && other.app.binary == known.app.binary
        });

        match place {
            Some(place) if self.apps[place] == known && (place == 0 || !fresh) => return false,
            Some(place) => {
                self.apps.remove(place);
                self.apps.insert(if fresh { 0 } else { place }, known);
            }
            None => {
                self.apps.insert(0, known);
                self.apps.truncate(MAX_APPS);
            }
        }
        self.changed = true;

        place.is_none()
    }

    /// Whether programs other than the one of `app` play under the same entry.
    pub fn shared(&self, app: &Identity) -> bool {
        self.apps
            .iter()
            .any(|known| known.app.entry == app.entry && known.app.binary != app.binary)
    }

    /// Writes once for any number of changes.
    pub fn save(&mut self) {
        if !std::mem::take(&mut self.changed) {
            return;
        }

        if let Some(path) = &self.path
            && let Err(error) = write(path, &self.apps)
        {
            stilra_log::warn!("app", "could not remember app volumes: {error}");
        }
    }
}

fn read(path: &PathBuf) -> io::Result<Vec<Known>> {
    let mut text = String::new();
    File::open(path)?
        .take(MAX_BYTES)
        .read_to_string(&mut text)?;

    Ok(text.lines().filter_map(parse).take(MAX_APPS).collect())
}

fn parse(line: &str) -> Option<Known> {
    let mut fields = line.split('\t');
    let mut text = || {
        fields
            .next()
            .map(|field| (!field.is_empty()).then(|| field.to_owned()))
    };
    let (entry, name, id, binary, icon) = (text()?, text()?, text()?, text()?, text()?);
    let muted = fields.next()? == "muted";
    let volume = fields
        .next()?
        .split(' ')
        .map(|level| level.parse().ok())
        .collect::<Option<Vec<u32>>>()?;

    if entry.is_none() || fields.next().is_some() || volume.len() > MAX_CHANNELS {
        return None;
    }

    Some(Known {
        app: Identity {
            entry,
            name,
            id,
            binary,
            icon,
            ..Identity::default()
        },
        volume,
        muted,
    })
}

fn write(path: &PathBuf, apps: &[Known]) -> io::Result<()> {
    let mut text = String::new();

    for known in apps {
        let app = &known.app;
        for field in [&app.entry, &app.name, &app.id, &app.binary, &app.icon] {
            // Names hold no control characters, so a tab ends every field.
            text.push_str(field.as_deref().unwrap_or_default());
            text.push('\t');
        }
        text.push_str(if known.muted { "muted" } else { "" });
        text.push('\t');
        let levels: Vec<String> = known.volume.iter().map(u32::to_string).collect();
        text.push_str(&levels.join(" "));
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
