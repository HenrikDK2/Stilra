use std::{collections::VecDeque, path::Path};

use stilra_app::result_artwork::{Artwork, CACHE_CAPACITY, Source, Worker};
use stilra_desktop::{
    DesktopEntry, Launch, report_launch_failure,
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

    pub fn launch(self, token: Option<&str>) {
        let (launch, usage, name) = match &self {
            Self::App(app) => match app.open() {
                Ok(launch) => (launch, Some(Usage::App(&app.id)), app.name.as_str()),
                Err(error) => {
                    report_launch_failure(&app.name, error);
                    return;
                }
            },
            Self::File(path) => {
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("file");

                match Launch::open_document(path) {
                    Ok(launch) => (launch, Some(Usage::Path(path)), name),
                    Err(error) => {
                        report_launch_failure(name, error);
                        return;
                    }
                }
            }
            Self::Copy(result) => (Launch::new("wl-copy").arg("--").arg(result), None, "copy"),
        };

        if let Err(error) = launch
            .activation_token(token.unwrap_or_default())
            .spawn_independent()
        {
            report_launch_failure(name, error);
        } else if let Some(usage) = usage {
            remember(usage);
        }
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
                    .all(|(a, b)| a.id == b.id && a.name == b.name && a.icon == b.icon)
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
    loading: Option<Source>,
    invalidated: bool,
}

impl ArtCache {
    pub fn update(&mut self, worker: &Worker, rows: &Results, selected: usize) -> bool {
        let mut completed = false;
        worker.drain_changes(|path| {
            let matches = |source: &Source| matches!(source, Source::File(p) if p == path);
            self.invalidated |= self.loading.as_ref().is_some_and(matches);
            let before = self.entries.len();
            self.entries.retain(|(source, _)| !matches(source));
            completed |= self.entries.len() != before;
        });
        worker
            .drain(|(source, _, artwork)| {
                completed = true;
                self.loading = None;
                if std::mem::take(&mut self.invalidated) {
                    return;
                }

                if self.entries.len() == CACHE_CAPACITY {
                    self.entries.pop_front();
                }

                self.entries.push_back((source, artwork));
            })
            .expect("artwork completion and wake are paired");

        if self.loading.is_none() && !rows.stale {
            let next = rows
                .rows
                .get(selected)
                .into_iter()
                .chain(&rows.rows)
                .filter_map(|row| row.artwork.as_ref())
                .find(|artwork| !self.entries.iter().any(|(source, _)| source == *artwork));
            if let Some(artwork) = next
                && worker.request(artwork.clone(), 2)
            {
                self.loading = Some(artwork.clone());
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

#[test]
fn replacing_a_visible_file_invalidates_both_cached_and_in_flight_art() {
    use std::{
        fs,
        os::{fd::AsFd, unix::fs::PermissionsExt},
        time::Duration,
    };
    use stilra_sys::event::wait_readable;

    let dir = std::env::temp_dir().join(format!("seek-artwork-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("script");
    let replace = |bytes: &str| {
        let pending = dir.join("staging");
        fs::write(&pending, bytes).unwrap();
        fs::set_permissions(&pending, fs::Permissions::from_mode(0o700)).unwrap();
        fs::rename(pending, &path).unwrap();
    };
    let source = Source::File(path.clone());
    let mut rows = Results::default();
    rows.rows.push(Row {
        title: "script".into(),
        detail: String::new(),
        artwork: Some(source.clone()),
    });
    let worker = Worker::start(32).unwrap();
    let mut cache = ArtCache::default();
    let drain = |cache: &mut ArtCache| {
        assert!(wait_readable(worker.as_fd(), Duration::from_secs(10)).unwrap());
        assert!(cache.update(&worker, &rows, 0));
    };

    replace("#!/bin/false\n");
    assert!(!cache.update(&worker, &rows, 0));
    drain(&mut cache);
    assert!(matches!(cache.get(&source), Some(Artwork::Program(_))));
    assert!(!cache.update(&worker, &rows, 0));
    assert!(cache.loading.is_none());

    replace("plain");
    assert!(wait_readable(worker.changes_fd().unwrap(), Duration::from_secs(2)).unwrap());
    assert!(cache.update(&worker, &rows, 0));
    assert!(cache.get(&source).is_none());
    // Complete the plain-file lookup but change its source before accepting it.
    assert!(wait_readable(worker.as_fd(), Duration::from_secs(10)).unwrap());
    replace("#!/bin/false\n");
    drain(&mut cache);
    assert!(cache.entries.is_empty() && cache.loading.is_some());
    drain(&mut cache);
    assert!(matches!(cache.get(&source), Some(Artwork::Program(_))));
    fs::remove_dir_all(dir).unwrap();
}
