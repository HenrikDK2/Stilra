use std::{collections::VecDeque, path::Path};

use stilra_app::result_artwork::{Artwork, Source, Worker};
use stilra_desktop::{
    DesktopEntry, Launch,
    search::{Matches, Usage, remember},
};

pub struct Row {
    pub title: String,
    pub detail: String,
    pub artwork: Option<Source>,
}

pub enum Action {
    App(Box<DesktopEntry>),
    File(std::path::PathBuf),
    Copy(String),
}

impl Action {
    pub fn activation_id(&self) -> Option<String> {
        match self {
            Self::App(app) => Some(app.id.clone()),
            Self::File(_) => Some(String::new()),
            Self::Copy(_) => None,
        }
    }

    pub fn launch(self, token: Option<&str>) -> std::io::Result<()> {
        let (launch, usage) = match &self {
            Self::App(app) => (app.launch_with_terminal(&[]), Some(Usage::App(&app.id))),
            Self::File(path) => (Some(Launch::open_document(path)), Some(Usage::Path(path))),
            Self::Copy(result) => (Some(Launch::new("wl-copy").arg("--").arg(result)), None),
        };

        if let Some(launch) = launch {
            launch
                .activation_token(token.unwrap_or_default())
                .spawn_independent()?;

            if let Some(usage) = usage {
                remember(usage);
            }
        }

        Ok(())
    }
}

#[derive(Default)]
pub struct Results {
    pub rows: Vec<Row>,
    /// The rows still belong to the previous query, which this one has not answered yet.
    pub stale: bool,
    snapshot: Option<Matches>,
}

impl Results {
    /// Whether the top row of `snapshot` is the item already on top here.
    pub fn same_top(&self, snapshot: &Matches) -> bool {
        let Some(previous) = &self.snapshot else {
            return false;
        };

        match (previous.apps.first(), snapshot.apps.first()) {
            (Some(a), Some(b)) => a.id == b.id,
            (None, None) => {
                previous.files.first().map(|f| &f.path) == snapshot.files.first().map(|f| &f.path)
            }
            _ => false,
        }
    }

    pub fn update(&mut self, snapshot: Matches, home: &Path) -> bool {
        // Rows are shared across snapshots only while the app rows are the same items.
        let same_apps = self.snapshot.as_ref().is_some_and(|previous| {
            previous.apps.len() == snapshot.apps.len()
                && previous
                    .apps
                    .iter()
                    .zip(snapshot.apps.iter())
                    .all(|(a, b)| a.id == b.id)
        });

        if !same_apps {
            self.snapshot = None;
            self.rows.clear();
        }

        if self.snapshot.is_none() {
            self.rows.extend(snapshot.apps.iter().map(|app| Row {
                title: app.name.clone(),
                detail: String::new(),
                artwork: Some(Source::App {
                    id: app.id.clone(),
                    icon: app.icon.clone(),
                }),
            }));
        }

        let previous_files = self.snapshot.as_ref().map_or(0, |previous| {
            previous
                .files
                .iter()
                .zip(&snapshot.files)
                .take_while(|(a, b)| a == b)
                .count()
        });
        let kept = snapshot.apps.len() + previous_files;
        let changed = self.snapshot.is_none()
            || kept != self.rows.len()
            || previous_files != snapshot.files.len();
        self.rows.truncate(kept);
        self.rows
            .extend(snapshot.files.iter().skip(previous_files).map(|entry| {
                let path = &entry.path;
                let parent = path.parent().unwrap_or(home);
                let relative = parent.strip_prefix(home).unwrap_or(parent);

                let detail = if relative.as_os_str().is_empty() {
                    "Home".into()
                } else {
                    relative.to_string_lossy().replace('/', " / ")
                };

                Row {
                    title: path
                        .file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy()
                        .into_owned(),
                    detail,
                    artwork: (!entry.directory).then(|| Source::File(path.clone())),
                }
            }));
        self.snapshot = Some(snapshot);

        changed
    }

    pub fn path_index(&self, index: usize, snapshot: &Matches) -> Option<usize> {
        let previous = self.snapshot.as_ref()?;
        let file = previous
            .files
            .get(index.checked_sub(previous.apps.len())?)?;

        snapshot
            .files
            .iter()
            .position(|entry| entry.path == file.path)
            .map(|index| snapshot.apps.len() + index)
    }

    pub fn is_path(&self, index: usize) -> bool {
        self.snapshot.as_ref().is_some_and(|snapshot| {
            index >= snapshot.apps.len() && index < snapshot.apps.len() + snapshot.files.len()
        })
    }

    pub fn containing_folder(&self, index: usize) -> Option<&Path> {
        if self.stale {
            return None;
        }
        let snapshot = self.snapshot.as_ref()?;
        let path = if let Some(app) = snapshot.apps.get(index) {
            &app.path
        } else {
            &snapshot.files.get(index - snapshot.apps.len())?.path
        };
        path.parent().filter(|parent| parent.is_absolute())
    }

    pub fn action(&self, index: usize, containing_folder: bool) -> Option<Action> {
        let snapshot = self.snapshot.as_ref()?;

        if containing_folder && let Some(parent) = self.containing_folder(index) {
            return Some(Action::File(parent.to_owned()));
        }

        if let Some(app) = snapshot.apps.get(index) {
            Some(Action::App(Box::new(app.clone())))
        } else {
            snapshot
                .files
                .get(index - snapshot.apps.len())
                .map(|entry| Action::File(entry.path.clone()))
        }
    }
}

#[derive(Default)]
pub struct ArtCache {
    entries: VecDeque<(Source, Option<Artwork>)>,
    loading: bool,
}

impl ArtCache {
    pub fn update(&mut self, worker: &Worker, rows: &Results, selected: usize) -> bool {
        let mut completed = false;
        worker
            .drain(|(source, _, artwork)| {
                completed = true;
                self.loading = false;

                if self.entries.len() == 32 {
                    self.entries.pop_front();
                }

                self.entries.push_back((source, artwork));
            })
            .expect("artwork completion and wake are paired");

        if !self.loading {
            let next = rows
                .rows
                .get(selected)
                .into_iter()
                .chain(&rows.rows)
                .filter_map(|row| row.artwork.as_ref())
                .find(|artwork| !self.entries.iter().any(|(source, _)| source == *artwork));
            if let Some(artwork) = next {
                self.loading = worker.request(artwork.clone(), 2);
            }
        }

        completed
    }

    pub fn get(&self, source: &Source) -> Option<&Artwork> {
        self.entries
            .iter()
            .find(|(key, _)| *key == *source)?
            .1
            .as_ref()
    }
}
