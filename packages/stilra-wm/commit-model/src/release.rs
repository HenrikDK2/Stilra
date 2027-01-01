//! Which client buffers wait to go back to their client, and for what.

use crate::direct::DirectPresent;
use crate::readback::Retry;
use crate::syncobj::{self, Releases};
use stilra_sys::event::Poll;
use wayland_server::{Resource, backend::ObjectId, protocol::wl_buffer::WlBuffer};

/// Answers whether any surface still holds a buffer.
pub trait Held {
    fn holds(&mut self, buffer: &WlBuffer) -> bool;
}

/// A copy that still reads a buffer whose surface is gone.
pub trait OrphanCopy {
    /// Whether the pixels are readable; arms `retry` while they are not.
    fn ready(&mut self, poll: &Poll, retry: &mut Retry) -> std::io::Result<bool>;
}

/// Buffers waiting for the frames of one monitor.
#[derive(Default)]
struct Queue {
    next: Vec<WlBuffer>,
    submitted: Vec<WlBuffer>,
    /// Shm buffers a frame copies on the GPU; dropping one releases it.
    next_shm: Vec<DirectPresent>,
    submitted_shm: Vec<DirectPresent>,
}

impl Queue {
    fn holds(&self, buffer: &WlBuffer) -> bool {
        self.next.contains(buffer) || self.submitted.contains(buffer)
    }

    fn submit(&mut self) {
        if self.submitted.is_empty() {
            std::mem::swap(&mut self.next, &mut self.submitted);
        } else {
            let mut seen: std::collections::HashSet<_> =
                self.submitted.iter().map(Resource::id).collect();
            for buffer in self.next.drain(..) {
                if seen.insert(buffer.id()) {
                    self.submitted.push(buffer);
                }
            }
        }

        if self.submitted_shm.is_empty() {
            std::mem::swap(&mut self.next_shm, &mut self.submitted_shm);
        } else {
            self.submitted_shm.append(&mut self.next_shm);
        }
    }
}

pub struct Release<C> {
    /// The queue of the monitor whose turn it is.
    queue: Queue,
    /// The others, in no order; a slow monitor delays only the buffers it showed.
    others: Vec<(u32, Queue)>,
    pub orphans: Vec<(C, WlBuffer)>,
    pub syncobj: Releases,
    /// Scratch for the surfaces' snapshot; cleared at the start of every release pass.
    pub holds_scratch: Vec<ObjectId>,
}

impl<C> Default for Release<C> {
    fn default() -> Self {
        Self {
            queue: Queue::default(),
            others: Vec::new(),
            orphans: Vec::new(),
            syncobj: Releases::default(),
            holds_scratch: Vec::new(),
        }
    }
}

impl<C: OrphanCopy> Release<C> {
    pub fn reap_copies(&mut self, poll: &Poll, retry: &mut Retry) {
        let mut i = 0;

        while i < self.orphans.len() {
            let ready = self.orphans[i]
                .0
                .ready(poll, retry)
                .inspect_err(|error| stilra_log::warn!("dmabuf", "retired readback: {error}"));
            if matches!(ready, Ok(false)) {
                i += 1;
            } else {
                let (_, buffer) = self.orphans.swap_remove(i);
                self.retire(Some(buffer));
            }
        }
    }

    #[inline]
    pub fn pending(&self) -> bool {
        !self.queue.next.is_empty() || !self.queue.next_shm.is_empty()
    }

    /// Keeps a shm buffer held until the frame that copies from its pages completes.
    pub fn retire_shm(&mut self, buffer: DirectPresent) {
        self.queue.next_shm.push(buffer);
    }

    pub fn retire(&mut self, buffer: Option<WlBuffer>) {
        if let Some(buffer) = buffer
            && (buffer.is_alive() || self.syncobj.has_buffer(&buffer))
            && !self.queue.next.contains(&buffer)
        {
            self.queue.next.push(buffer)
        }
    }

    /// Whether a frame or a copy may still read `buffer` before it is released.
    pub fn holds(&self, buffer: &WlBuffer) -> bool {
        self.queue.holds(buffer)
            || self.waits_elsewhere(buffer)
            || self.orphans.iter().any(|(_, orphan)| orphan == buffer)
    }

    /// Whether another monitor still has to show a frame without `buffer`.
    fn waits_elsewhere(&self, buffer: &WlBuffer) -> bool {
        self.others.iter().any(|(_, queue)| queue.holds(buffer))
    }

    pub fn submit(&mut self) {
        self.queue.submit();
    }

    /// Exchanges the current queue with the one kept for `monitor`, made on first use.
    pub fn exchange(&mut self, monitor: u32) {
        let index = self
            .others
            .iter()
            .position(|(kept, _)| *kept == monitor)
            .unwrap_or_else(|| {
                self.others.push((monitor, Queue::default()));
                self.others.len() - 1
            });

        std::mem::swap(&mut self.queue, &mut self.others[index].1);
    }

    /// Runs `act` with the queue of `monitor`, or the current one without.
    pub fn with(&mut self, monitor: Option<u32>, act: impl FnOnce(&mut Self)) {
        let Some(monitor) = monitor else {
            return act(self);
        };

        self.exchange(monitor);
        act(self);
        self.exchange(monitor);
    }

    /// `monitor` is gone: its buffers wait for the next frame of the current one.
    pub fn merge(&mut self, monitor: u32) {
        let Some(index) = self.others.iter().position(|(kept, _)| *kept == monitor) else {
            return;
        };

        let (_, gone) = self.others.swap_remove(index);

        for buffer in gone.submitted.into_iter().chain(gone.next) {
            self.retire(Some(buffer));
        }

        self.queue.next_shm.extend(gone.submitted_shm);
        self.queue.next_shm.extend(gone.next_shm);
    }

    /// Releases submitted buffers and syncobj points that neither this state nor `held` holds.
    pub fn release_submitted(&mut self, held: &mut impl Held) {
        let mut submitted = std::mem::take(&mut self.queue.submitted);

        for b in submitted.drain(..) {
            if b.is_alive()
                && !held.holds(&b)
                // perf-ok: small bounded `orphans`; linear scan beats building an index
                && !self.orphans.iter().any(|(_, buffer)| buffer == &b)
                // perf-ok: small bounded `next`; linear scan beats building an index
                && !self.queue.next.contains(&b)
                && !self.waits_elsewhere(&b)
            {
                b.release()
            }
        }

        self.queue.submitted = submitted;
        self.queue.submitted_shm.clear();
        self.signal_points(held);
    }

    /// Signals the points of buffers neither this release state nor `held` holds.
    pub fn signal_points(&mut self, held: &mut impl Held) {
        if self.syncobj.points.is_empty() {
            return;
        }

        let mut points = std::mem::take(&mut self.syncobj.points);

        points.retain(|(buffer, point)| {
            let kept = self.holds(buffer) || held.holds(buffer);

            if !kept {
                syncobj::signal(Some(buffer), point);
            }

            kept
        });

        self.syncobj.points = points;
    }
}
