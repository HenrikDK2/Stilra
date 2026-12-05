use std::{
    io,
    process::Child,
    sync::{Arc, Mutex},
    time::Duration,
};

use stilra_app::{
    Completions, Lane, WorkerPool,
    priority_lanes::{Job, PriorityLanes},
};

use stilra_desktop::Launch;
use stilra_sys::inotify::DirectoryWatch;

use crate::{
    fileops::{Engine, Job as Operation, Notice},
    loader::{Loaded, Task},
    thumb::Loader as Thumbnails,
};

pub type Device = [u32; 2];

#[derive(Clone, Copy)]
pub enum Priority {
    Listing,
    Visible,
    Metadata,
    Prefetch,
}

pub enum Reply {
    Loaded {
        worker: usize,
        token: u64,
        result: Loaded,
    },
    Started(io::Result<Child>),
    DefaultSaved(io::Result<()>),
    Operation(Box<Operation>, Notice),
}

enum Work {
    Launch(Launch),
    SetDefault(String, Box<stilra_desktop::DesktopEntry>),
    Operation(Box<Operation>),
}

pub struct Lanes {
    workers: WorkerPool<Reply>,
    watch: Arc<DirectoryWatch>,
    loaders: PriorityLanes<Task, Device>,
    operations: Lane<Work>,
    thumbnails: Arc<Mutex<Thumbnails>>,
}

impl Lanes {
    pub fn new(watch: Arc<DirectoryWatch>) -> io::Result<(Self, Completions<Reply>)> {
        let results = Completions::new(8)?;
        let workers = results.workers();
        let mut engine = Engine::default();
        let operations = workers.lane("files-operations", 8, move |work| match work {
            Work::Launch(mut launch) => Reply::Started(launch.spawn()),
            Work::SetDefault(mime, app) => {
                Reply::DefaultSaved(stilra_desktop::MimeHandlers::set_default(&mime, &app))
            }
            Work::Operation(job) => {
                let (job, notice) = engine.run(*job);
                Reply::Operation(Box::new(job), notice)
            }
        })?;
        let thumbnails = Arc::default();
        let primary = open_loader(&workers, &watch, &thumbnails, 0)?;
        let loaders = PriorityLanes::new(primary, 64, Duration::from_millis(300))
            .disconnect_message("loader disconnected");

        Ok((
            Self {
                workers,
                watch,
                operations,
                loaders,
                thumbnails,
            },
            results,
        ))
    }

    pub fn load(
        &mut self,
        token: u64,
        device: Option<Device>,
        priority: Priority,
        task: Task,
    ) -> bool {
        self.loaders.submit(token, device, priority as usize, task)
    }

    pub fn cancel(&mut self, token: u64) {
        self.loaders.cancel(token);
    }

    pub fn finished(&mut self, worker: usize) {
        self.loaders.finished(worker);
    }

    pub fn launch(&self, command: Launch) -> bool {
        self.operations.submit(Work::Launch(command)).is_ok()
    }

    pub fn set_default(&self, mime: String, app: stilra_desktop::DesktopEntry) -> bool {
        self.operations
            .submit(Work::SetDefault(mime, Box::new(app)))
            .is_ok()
    }

    pub fn operation(&self, job: Box<Operation>) -> bool {
        self.operations.submit(Work::Operation(job)).is_ok()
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
) -> io::Result<Lane<Job<Task, Device>>> {
    let watch = watch.clone();
    let thumbnails = thumbnails.clone();
    workers.lane("files-loader", 1, move |job: Job<Task, Device>| {
        Reply::Loaded {
            worker: index,
            token: job.token,
            result: job.task.run(&watch, &thumbnails),
        }
    })
}
