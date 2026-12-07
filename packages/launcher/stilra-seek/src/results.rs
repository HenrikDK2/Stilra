use std::{collections::VecDeque, path::Path};

use stilra_app::result_artwork::{Artwork, Source, Worker};
use stilra_desktop::{DesktopEntry, Launch, search::Matches};

pub struct Row {
    pub title: String,
    pub detail: String,
    pub artwork: Source,
}

pub enum Action {
    App(DesktopEntry),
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
        let launch = match self {
            Self::App(app) => app.launch_with_terminal(&[]),
            Self::File(path) => Some(Launch::open_document(&path)),
            Self::Copy(result) => Some(Launch::new("wl-copy").arg("--").arg(result)),
        };

        if let Some(launch) = launch {
            launch
                .activation_token(token.unwrap_or_default())
                .spawn_independent()?;
        }

        Ok(())
    }
}

#[derive(Default)]
pub struct Results {
    pub rows: Vec<Row>,
    snapshot: Option<Matches>,
}

impl Results {
    pub fn update(&mut self, snapshot: Matches, home: &Path) {
        if self.snapshot.is_none() {
            self.rows.extend(snapshot.apps.iter().map(|app| Row {
                title: app.name.clone(),
                detail: String::new(),
                artwork: Source::App {
                    id: app.id.clone(),
                    icon: app.icon.clone(),
                },
            }));
        }

        let previous_files = self.rows.len() - snapshot.apps.len();
        self.rows
            .extend(snapshot.files.iter().skip(previous_files).map(|path| {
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
                    artwork: Source::File(path.clone()),
                }
            }));
        self.snapshot = Some(snapshot);
    }

    pub fn action(&self, index: usize) -> Option<Action> {
        let snapshot = self.snapshot.as_ref()?;

        if let Some(app) = snapshot.apps.get(index) {
            Some(Action::App(app.clone()))
        } else {
            snapshot
                .files
                .get(index - snapshot.apps.len())
                .cloned()
                .map(Action::File)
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
                .find(|row| {
                    !self
                        .entries
                        .iter()
                        .any(|(source, _)| source == &row.artwork)
                });
            if let Some(row) = next {
                self.loading = worker.request(row.artwork.clone(), 2);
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
