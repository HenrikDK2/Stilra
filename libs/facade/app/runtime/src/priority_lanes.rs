use std::{collections::VecDeque, io, time::Duration};

use stilra_sys::time::monotonic_ns;

use crate::Lane;

/// A scheduled request with a caller-provided identity and optional affinity.
///
/// ```
/// use stilra_app_runtime::priority_lanes::Job;
/// fn perform(job: Job<String, u64>) -> (u64, usize) {
///     (job.token, job.task.len())
/// }
/// ```
pub struct Job<J, K> {
    pub token: u64,
    pub task: J,
    affinity: Option<K>,
}

struct Worker<J, K> {
    tasks: Lane<Job<J, K>>,
    dedicated: Option<K>,
    active: Option<(Option<K>, u64)>,
}

impl<J, K> Worker<J, K> {
    fn new(tasks: Lane<Job<J, K>>) -> Self {
        Self {
            tasks,
            dedicated: None,
            active: None,
        }
    }
}

/// Serves priority queues in order and isolates slow work by affinity.
/// Call `finished` on completion, and arm the deadline returned by `advance`.
///
/// ```no_run
/// use std::time::Duration;
/// use stilra_app_runtime::{Completions, priority_lanes::{Job, PriorityLanes}};
/// let replies = Completions::new(8)?;
/// let open = |index| replies.lane("metadata", 1, move |job: Job<String, u64>| (index, job.token));
/// let mut queue = PriorityLanes::<_, _>::new(open(0)?, 64, Duration::from_millis(300));
/// queue.submit(7, Some(1), 0, "metadata".into());
/// let deadline = queue.advance(stilra_app_runtime::wl::monotonic_ns(), open)?;
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct PriorityLanes<J, K, const WORKERS: usize = 3, const PRIORITIES: usize = 4> {
    workers: [Option<Worker<J, K>>; WORKERS],
    waiting: [VecDeque<Job<J, K>>; PRIORITIES],
    capacity: usize,
    slow_ns: u64,
    disconnect_message: &'static str,
}

impl<J, K: Copy + Eq, const WORKERS: usize, const PRIORITIES: usize>
    PriorityLanes<J, K, WORKERS, PRIORITIES>
{
    pub fn new(primary: Lane<Job<J, K>>, capacity: usize, slow_after: Duration) -> Self {
        assert!(WORKERS > 0);
        let mut scheduler = Self {
            workers: std::array::from_fn(|_| None),
            waiting: std::array::from_fn(|_| VecDeque::new()),
            capacity,
            slow_ns: slow_after.as_nanos().min(u128::from(u64::MAX)) as u64,
            disconnect_message: "worker disconnected",
        };

        scheduler.workers[0] = Some(Worker::new(primary));

        scheduler
    }

    pub fn disconnect_message(mut self, message: &'static str) -> Self {
        self.disconnect_message = message;
        self
    }

    pub fn submit(&mut self, token: u64, affinity: Option<K>, priority: usize, task: J) -> bool {
        let Some(queue) = self.waiting.get_mut(priority) else {
            return false;
        };

        if queue.len() == self.capacity {
            return false;
        }

        queue.push_back(Job {
            token,
            affinity,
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
        if let Some(worker) = &mut self.workers[worker] {
            worker.active = None;
        }
    }

    pub fn advance(
        &mut self,
        now: u64,
        open: impl FnOnce(usize) -> io::Result<Lane<Job<J, K>>>,
    ) -> io::Result<Option<u64>> {
        self.redirect_slow(now, open)?;
        let isolated = self
            .workers
            .each_ref()
            .map(|lane| lane.as_ref().and_then(|worker| worker.dedicated));
        for lane in &mut self.workers {
            let Some(worker) = lane.as_mut().filter(|worker| worker.active.is_none()) else {
                continue;
            };

            let dedicated = worker.dedicated;
            let job = self.waiting.iter_mut().find_map(|queue| {
                let index = queue.iter().position(|job| match dedicated {
                    Some(device) => job.affinity == Some(device),
                    None => job.affinity.is_none() || !isolated.contains(&job.affinity),
                })?;
                queue.remove(index)
            });

            if let Some(job) = job {
                let device = job.affinity;
                worker
                    .tasks
                    .submit(job)
                    .map_err(|_| io::Error::other(self.disconnect_message))?;
                worker.active = Some((device, monotonic_ns().saturating_add(self.slow_ns)));
            } else if dedicated.is_some() {
                *lane = None;
            }
        }

        Ok(self.slow_primary().map(|(_, _, deadline)| deadline))
    }

    fn redirect_slow(
        &mut self,
        now: u64,
        open: impl FnOnce(usize) -> io::Result<Lane<Job<J, K>>>,
    ) -> io::Result<()> {
        let Some((index, device, deadline)) = self.slow_primary() else {
            return Ok(());
        };

        if now >= deadline
            && let Some(spare) = self.workers.iter().position(Option::is_none)
        {
            self.workers[spare] = Some(Worker::new(open(spare)?));
            self.workers[index]
                .as_mut()
                .expect("the lane has a worker")
                .dedicated = Some(device);
        }

        Ok(())
    }

    fn slow_primary(&self) -> Option<(usize, K, u64)> {
        self.workers.iter().position(Option::is_none)?;
        self.workers.iter().enumerate().find_map(|(index, lane)| {
            let lane = lane.as_ref().filter(|lane| lane.dedicated.is_none())?;
            let (device, deadline) = lane.active?;
            Some((index, device?, deadline))
        })
    }
}
