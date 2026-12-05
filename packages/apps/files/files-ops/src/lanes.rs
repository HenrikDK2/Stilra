use std::{
    collections::VecDeque,
    io,
    process::Child,
    sync::{Arc, Mutex},
};

use stilra_app::{Completions, Lane, WorkerPool};
use stilra_desktop::Launch;
use stilra_sys::{inotify::DirectoryWatch, time::monotonic_ns};

use crate::{
    fileops::{Engine, Job as Operation, Notice},
    loader::{Loaded, Task},
    thumb::Loader as Thumbnails,
};

const SLOW_NS: u64 = 300_000_000;
const MAX_LOADERS: usize = 3;
const MAX_WAITING: usize = 64;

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

struct Job {
    token: u64,
    device: Option<Device>,
    task: Task,
}

struct LoadLane {
    tasks: Lane<Job>,
    dedicated: Option<Device>,
    active: Option<(Option<Device>, u64)>,
}

pub struct Lanes {
    workers: WorkerPool<Reply>,
    watch: Arc<DirectoryWatch>,
    loaders: [Option<LoadLane>; MAX_LOADERS],
    waiting: [VecDeque<Job>; 4],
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
        let mut lanes = Self {
            workers,
            watch,
            operations,
            loaders: Default::default(),
            waiting: Default::default(),
            thumbnails: Arc::default(),
        };

        lanes.open_loader(0)?;

        Ok((lanes, results))
    }

    fn open_loader(&mut self, index: usize) -> io::Result<()> {
        let watch = self.watch.clone();
        let thumbnails = self.thumbnails.clone();
        let tasks = self
            .workers
            .lane("files-loader", 1, move |job: Job| Reply::Loaded {
                worker: index,
                token: job.token,
                result: job.task.run(&watch, &thumbnails),
            })?;
        self.loaders[index] = Some(LoadLane {
            tasks,
            dedicated: None,
            active: None,
        });

        Ok(())
    }

    pub fn load(
        &mut self,
        token: u64,
        device: Option<Device>,
        priority: Priority,
        task: Task,
    ) -> bool {
        let queue = &mut self.waiting[priority as usize];

        if queue.len() == MAX_WAITING {
            return false;
        }

        queue.push_back(Job {
            token,
            device,
            task,
        });
        true
    }

    pub fn cancel(&mut self, token: u64) {
        for queue in &mut self.waiting {
            queue.retain(|job| job.token != token);
        }
    }

    pub fn finished(&mut self, worker: usize) {
        if let Some(loader) = &mut self.loaders[worker] {
            loader.active = None;
        }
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
        self.redirect_slow(now)?;
        let isolated = self
            .loaders
            .each_ref()
            .map(|lane| lane.as_ref().and_then(|worker| worker.dedicated));
        for lane in &mut self.loaders {
            let Some(worker) = lane.as_mut().filter(|worker| worker.active.is_none()) else {
                continue;
            };

            let dedicated = worker.dedicated;
            let job = self.waiting.iter_mut().find_map(|queue| {
                let index = queue.iter().position(|job| match dedicated {
                    Some(device) => job.device == Some(device),
                    None => job.device.is_none() || !isolated.contains(&job.device),
                })?;
                queue.remove(index)
            });

            if let Some(job) = job {
                let device = job.device;
                worker
                    .tasks
                    .submit(job)
                    .map_err(|_| io::Error::other("loader disconnected"))?;
                worker.active = Some((device, monotonic_ns().saturating_add(SLOW_NS)));
            } else if dedicated.is_some() {
                *lane = None;
            }
        }

        Ok(self.slow_primary().map(|(_, _, deadline)| deadline))
    }

    fn redirect_slow(&mut self, now: u64) -> io::Result<()> {
        let Some((index, device, deadline)) = self.slow_primary() else {
            return Ok(());
        };

        if now >= deadline
            && let Some(spare) = self.loaders.iter().position(Option::is_none)
        {
            self.open_loader(spare)?;
            self.loaders[index].as_mut().unwrap().dedicated = Some(device);
        }

        Ok(())
    }

    fn slow_primary(&self) -> Option<(usize, Device, u64)> {
        self.loaders.iter().position(Option::is_none)?;
        self.loaders.iter().enumerate().find_map(|(index, lane)| {
            let lane = lane.as_ref().filter(|lane| lane.dedicated.is_none())?;
            let (device, deadline) = lane.active?;
            Some((index, device?, deadline))
        })
    }
}
