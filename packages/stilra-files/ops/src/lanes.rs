use std::{
    io,
    sync::{Arc, Mutex},
    time::Duration,
};

use stilra_app_runtime::{
    Completions, Lane, WorkerPool,
    priority_lanes::{Job, PriorityLanes},
    profiling,
};

use stilra_desktop_entries::Launch;
use stilra_sys::inotify::DirectoryWatch;

use crate::{
    fileops::{Engine, Job as Operation, Notice},
    loader::{IconTask, Loaded, Task},
    properties::{Edit, Edited, Properties, PropertyLease, PropertyWatch},
    thumb::Loader as Thumbnails,
};

use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

use stilra_os_files::file_usage::Usage;

mod search;
mod sharing;

use crate::devices::sharing::{Action, Error, Status};
pub use search::{SearchRequest, SearchUpdate};

pub type Device = [u32; 2];

#[derive(Clone, Copy)]
pub enum Priority {
    Listing,
    Visible,
    Metadata,
    Prefetch,
}

pub enum Reply {
    Search(Option<SearchUpdate>),
    Sharing(u64, PathBuf, Box<Action>, Box<Result<Status, Error>>),
    Loaded {
        worker: usize,
        token: u64,
        result: Loaded,
    },
    Started(io::Result<()>),
    DefaultSaved(io::Result<()>),
    Operation(Box<Operation>, Notice),
    Property(u64, PropertyReply),
    FolderSize(Option<u64>),
    Video(crate::thumb::Result),
    /// An image tile from the parallel decoder lane of the request's slot.
    Tile(usize, u64, crate::thumb::Result),
    Icons(Loaded),
}

pub enum PropertyReply {
    Read(io::Result<Box<Properties>>),
    Progress(Usage),
    Scanned(Usage, Option<PropertyLease>),
    Edited(io::Result<Edited>),
}

pub enum PropertyTask {
    Read(Vec<PathBuf>, crate::thumb::Limits, Arc<AtomicBool>),
    Scan(Vec<PathBuf>, Arc<AtomicBool>, Option<Arc<PropertyWatch>>),
    Edit(Edit),
}

impl PropertyTask {
    fn run(self, progress: impl FnMut(Usage)) -> PropertyReply {
        match self {
            Self::Read(paths, limits, stop) => {
                let result = if stop.load(Ordering::Relaxed) {
                    Err(io::Error::from(io::ErrorKind::Interrupted))
                } else {
                    Properties::read(&paths, limits, &stop).map(Box::new)
                };
                PropertyReply::Read(result)
            }
            Self::Scan(paths, stop, watch) => {
                let (usage, lease) = Properties::scan(&paths, &stop, watch, progress);
                PropertyReply::Scanned(usage, lease)
            }
            Self::Edit(edit) => PropertyReply::Edited(edit.run()),
        }
    }
}

enum Work {
    Launch(Launch),
    SetDefault(String, Box<stilra_desktop_entries::DesktopEntry>),
    Operation(Box<Operation>),
}

type LoaderTask = (Task, profiling::Request);
type LoaderLane = Lane<Job<LoaderTask, Device>>;
type FolderSizeRequest = (PathBuf, Arc<AtomicBool>);

pub struct Lanes {
    sharing: sharing::Sharing,
    search: Option<search::SearchLane>,
    workers: WorkerPool<Reply>,
    watch: Arc<DirectoryWatch>,
    loaders: PriorityLanes<LoaderTask, Device>,
    operations: Lane<Work>,
    properties: Lane<(u64, PropertyTask)>,
    folder_sizes: Option<Lane<FolderSizeRequest>>,
    thumbnails: Arc<Mutex<Thumbnails>>,
    /// One idle-priority worker, so decoder processes never compete with image tiles.
    video: Lane<crate::thumb::Request>,
    /// Parallel image decoders; empty unless `files-thumb-parallel` is on.
    decoders: Vec<Lane<crate::thumb::Request>>,
    /// Theme artwork for the first view runs beside the listing, never queued behind it.
    /// Symbols and file types have a thread each, so neither waits for the other.
    icons: Lane<IconTask>,
    types: Lane<IconTask>,
}

impl Lanes {
    pub fn new(watch: Arc<DirectoryWatch>) -> io::Result<(Self, Completions<Reply>)> {
        let results = Completions::new(8)?;
        let workers = results.workers();
        let mut engine = Engine::default();
        let operations = workers.lane("files-operations", 8, move |work| match work {
            Work::Launch(launch) => Reply::Started(launch.spawn_independent()),
            Work::SetDefault(mime, app) => Reply::DefaultSaved(
                stilra_desktop_entries::MimeHandlers::set_default(&mime, &app),
            ),
            Work::Operation(job) => {
                let (job, notice) = engine.run(*job);
                Reply::Operation(Box::new(job), notice)
            }
        })?;
        let thumbnails = Arc::default();
        let properties = workers.reporting_lane(
            "files-properties",
            4,
            |(token, task): (u64, PropertyTask), report| {
                let reply = task
                    .run(|usage| report(Reply::Property(token, PropertyReply::Progress(usage))));
                Reply::Property(token, reply)
            },
        )?;
        let video = {
            let thumbnails: Arc<Mutex<Thumbnails>> = Arc::clone(&thumbnails);
            let mut worker = crate::thumb::VideoWorker::default();
            workers.lane("files-video", 2, move |request: crate::thumb::Request| {
                stilra_sys::scheduling::idle_thread();
                Reply::Video(worker.load(&thumbnails, request))
            })?
        };

        // opt-switch: owner=lead since=2026-12-17
        let decoders = if stilra_sys::opt!("files-thumb-parallel") {
            (0..thumbnail_workers())
                .map(|_| {
                    let shared = Arc::clone(&thumbnails);
                    let mut decoder = crate::thumb::Decoder::default();
                    workers.lane("files-thumb", 2, move |request: crate::thumb::Request| {
                        stilra_sys::opt_active!("files-thumb-parallel");
                        let slot = request.slot;
                        Reply::Tile(slot, request.generation, decoder.load(request, &shared))
                    })
                })
                .collect::<io::Result<Vec<_>>>()?
        } else {
            Vec::new()
        };

        let icons = workers.lane("files-icons", 8, |task: IconTask| Reply::Icons(task.run()))?;
        let types = workers.lane("files-types", 64, |task: IconTask| Reply::Icons(task.run()))?;
        let primary = open_loader(&workers, &watch, &thumbnails, 0)?;
        let loaders = PriorityLanes::new(primary, 64, Duration::from_millis(300))
            .disconnect_message("loader disconnected");

        Ok((
            Self {
                workers,
                watch,
                operations,
                properties,
                folder_sizes: None,
                sharing: sharing::Sharing::default(),
                search: None,
                loaders,
                thumbnails,
                video,
                decoders,
                icons,
                types,
            },
            results,
        ))
    }

    pub fn search(&mut self, request: SearchRequest) -> io::Result<()> {
        if self.search.is_none() {
            self.search = Some(search::SearchLane::new(&self.workers)?);
        }

        self.search
            .as_ref()
            .expect("started search lane")
            .start(request)
    }

    pub fn cancel_search(&self) {
        if let Some(search) = &self.search {
            search.cancel();
        }
    }

    pub fn load(
        &mut self,
        token: u64,
        device: Option<Device>,
        priority: Priority,
        task: Task,
    ) -> bool {
        let request = profiling::Request::new();
        request.mark("service:files-submit", priority as u64);
        self.loaders
            .submit(token, device, priority as usize, (task, request))
    }

    /// Image tiles that may decode at once; zero routes them through the loader lanes.
    pub fn tile_slots(&self) -> usize {
        self.decoders.len()
    }

    /// Queue an image tile on decoder lane `request.slot`. Cancel by bumping its generation.
    pub fn tile(&self, request: crate::thumb::Request) -> bool {
        self.decoders
            .get(request.slot)
            .is_some_and(|lane| lane.submit(request).is_ok())
    }

    /// Load theme artwork on its own thread.
    pub fn icons(&self, task: IconTask) -> bool {
        let lane = match task {
            IconTask::Types(..) => &self.types,
            _ => &self.icons,
        };

        lane.submit(task).is_ok()
    }

    /// Queue a video frame request on its own lane. Cancel by bumping the request's generation.
    pub fn video(&self, request: crate::thumb::Request) -> bool {
        self.video.submit(request).is_ok()
    }

    pub fn cancel(&mut self, token: u64) {
        self.loaders.cancel(token);
    }

    pub fn property(&self, token: u64, task: PropertyTask) -> bool {
        self.properties.submit((token, task)).is_ok()
    }

    pub fn folder_size(&mut self, path: PathBuf, stop: Arc<AtomicBool>) -> bool {
        if self.folder_sizes.is_none() {
            self.folder_sizes = self
                .workers
                .lane("files-folder-size", 1, |(path, stop): FolderSizeRequest| {
                    stilra_sys::scheduling::idle_thread();
                    Reply::FolderSize(crate::folder_size::measure(&path, &stop))
                })
                .ok();
        }

        self.folder_sizes
            .as_ref()
            .is_some_and(|lane| lane.submit((path, stop)).is_ok())
    }

    pub fn finished(&mut self, worker: usize) {
        self.loaders.finished(worker);
    }

    pub fn launch(&self, command: Launch) -> bool {
        self.operations.submit(Work::Launch(command)).is_ok()
    }

    pub fn set_default(&self, mime: String, app: stilra_desktop_entries::DesktopEntry) -> bool {
        self.operations
            .submit(Work::SetDefault(mime, Box::new(app)))
            .is_ok()
    }

    /// Return the original job on backpressure so a queued operation keeps its place.
    pub fn operation(&self, job: Box<Operation>) -> Result<(), Box<Operation>> {
        use std::sync::mpsc::TrySendError::{Disconnected, Full};
        self.operations
            .submit(Work::Operation(job))
            .map_err(|error| match error {
                Full(Work::Operation(job)) | Disconnected(Work::Operation(job)) => job,
                _ => unreachable!("only submitted an operation"),
            })
    }

    pub fn advance(&mut self, now: u64) -> io::Result<Option<u64>> {
        self.loaders.advance(now, |index| {
            open_loader(&self.workers, &self.watch, &self.thumbnails, index)
        })
    }
}

fn open_loader(
    workers: &WorkerPool<Reply>,
    watch: &Arc<DirectoryWatch>,
    thumbnails: &Arc<Mutex<Thumbnails>>,
    index: usize,
) -> io::Result<LoaderLane> {
    let watch = watch.clone();
    let thumbnails = thumbnails.clone();
    workers.lane("files-loader", 1, move |job: Job<LoaderTask, Device>| {
        let (task, request) = job.task;
        Reply::Loaded {
            worker: index,
            token: job.token,
            result: task.run(request, &watch, &thumbnails),
        }
    })
}

/// Decoder threads for image tiles: one fewer than the cores, between one and four.
pub(crate) fn thumbnail_workers() -> usize {
    let cores = std::thread::available_parallelism().map_or(2, usize::from);
    cores.saturating_sub(1).clamp(1, 4)
}
