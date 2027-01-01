//! State of a commit deferred behind its dma-buf fence or copy (`State::defer_dma`).
use crate::commit::timing::Scheduler;
use crate::state::InputRegionUpdate;
use crate::state::State;
use crate::state::Surface;
use crate::state::window::WindowSurface as _;

use std::os::fd::OwnedFd;
use wm_buffer::staged::Update;

/// What the queued commits wait for.
pub(crate) struct TimedQueue {
    pub queued: bool,
    pub deadline: Option<u64>,
    pub ready: bool,
}

/// `State` operations of this module.
pub(crate) trait DmabufCommitStateOps {
    fn timed_queue_state(&self) -> TimedQueue;
}

impl DmabufCommitStateOps for State {
    fn timed_queue_state(&self) -> TimedQueue {
        let mut queued = false;
        let mut next = None;
        let mut ready = false;

        for surface in &self.surfaces {
            queued |= surface.dma.queue.iter().any(|entry| entry.timing_blocked);

            if let Some(head) = surface.dma.queue.front().filter(|head| head.timing_blocked) {
                match self.queue_deadline(surface, head) {
                    None => ready = true,
                    Some(u64::MAX) => {}
                    Some(deadline) => {
                        next = Some(next.map_or(deadline, |at: u64| at.min(deadline)))
                    }
                }
            }
        }

        TimedQueue {
            queued,
            deadline: next,
            ready,
        }
    }
}

trait DmabufCommitStateLocal {
    fn queue_deadline(&self, surface: &Surface, head: &Commit) -> Option<u64>;
}

impl DmabufCommitStateLocal for State {
    fn queue_deadline(&self, surface: &Surface, head: &Commit) -> Option<u64> {
        let Some(tree) = &head.tree else {
            return head_deadline(surface, head);
        };

        let mut deadline = None;

        // perf-ok: tree members are the few surfaces of one subsurface tree.
        for member in tree.members() {
            let Some(surface) = self.surfaces.iter().find(|surface| surface.obj == *member) else {
                continue;
            };

            let Some(entry) = surface.dma.queue.front().filter(|entry| {
                entry
                    .tree
                    .as_ref()
                    .is_some_and(|other| std::rc::Rc::ptr_eq(other, tree))
            }) else {
                return Some(u64::MAX);
            };

            deadline = deadline.max(head_deadline(surface, entry));
        }

        deadline
    }
}

fn head_deadline(surface: &Surface, head: &Commit) -> Option<u64> {
    if head.fence.is_some()
        || head.shm_copy.as_ref().is_some_and(|copy| !copy.ready())
        || surface.dma.restoring
        || (surface.dma.active_copy.is_some() && !head.copy.ready())
    {
        return Some(u64::MAX);
    }

    head.timing
        .deadline(&surface.frames.timing, surface.rect.is_some())
}

pub(super) use wm_commit_model::queue::AcquireFlags;
pub(super) use wm_commit_model::queue::Color;
pub(super) use wm_commit_model::queue::Commit;
pub(super) use wm_commit_model::queue::CopyState;

pub(super) fn snapshot_commit(
    surface: &mut Surface,
    callbacks: Option<usize>,
    fence: Option<OwnedFd>,
    needs_copy: bool,
    explicit: bool,
) -> Commit {
    let timing = surface.frames.timing.constraint(surface.sub.is_some());
    let timed = timing.wait || timing.at.is_some();

    let shm_lease = surface
        .staged
        .buffer
        .as_set()
        .and_then(crate::render::direct::DirectPresent::from_resource);
    Commit {
        roleless: !surface.has_role(),
        copy: if needs_copy {
            CopyState::Start
        } else {
            CopyState::Waiting
        },
        tree: None,
        drag_offset: None,
        timing: Default::default(),
        timing_blocked: timed,
        geometry: None,
        scale: surface.scaling.pending,
        shm_lease,
        presentation: Vec::new(),
        hint: None,
        blur: None,
        alpha: None,
        content: None,
        color: Color::default(),
        fence,
        fence_timeout: None,
        shm_copy: None,
        acquire: AcquireFlags {
            explicit,
            dropped: false,
        },
        buffer: Update::Preserve,
        damage: Vec::new(),
        opaque: None,
        input_region: InputRegionUpdate::Preserve,
        limits: surface.window.pending_limits,
        layer: surface.layer_shell.pending_layout,
        serial: None,
        profile_received_ns: 0,
        callbacks: surface
            .frames
            .callbacks
            .drain(surface.frames.committed..callbacks.unwrap_or(surface.frames.callbacks.len()))
            .collect(),
    }
}

pub(super) fn enqueue_commit(mut commit: Commit, surface: &mut Surface, scheduler: &mut Scheduler) {
    swap_commit(&mut commit, surface);
    surface.dma.coalesce(&mut commit);
    stilra_trace::profile::instant!(
        "surface-queued",
        [
            surface.id.into(),
            commit.profile_received_ns,
            u64::from(commit.fence.is_some()),
            u64::from(commit.timing_blocked),
        ]
    );
    scheduler.queued |= commit.timing_blocked;
    surface.dma.queue.push_back(commit);
}

// Exchange just the state owned by this commit. Requests received while its
// fence is pending stay on the surface for the next commit.
pub(super) fn swap_commit(commit: &mut Commit, surface: &mut Surface) {
    std::mem::swap(
        &mut commit.profile_received_ns,
        &mut surface.trace.received_ns,
    );
    std::mem::swap(&mut commit.drag_offset, &mut surface.drag.pending_offset);
    std::mem::swap(
        surface.frames.timing.slot(surface.sub.is_some()),
        &mut commit.timing,
    );
    std::mem::swap(&mut surface.content.pending, &mut commit.geometry);
    std::mem::swap(&mut surface.scaling.pending, &mut commit.scale);

    let feedback = if surface.sub.is_some() {
        &mut surface.frames.presentation.cached
    } else {
        &mut surface.frames.presentation.pending
    };

    std::mem::swap(feedback, &mut commit.presentation);
    std::mem::swap(
        surface.hints.tearing.commit_slot(surface.sub.is_some()),
        &mut commit.hint,
    );
    std::mem::swap(
        surface.material.blur.commit_slot(surface.sub.is_some()),
        &mut commit.blur,
    );
    std::mem::swap(
        surface
            .hints
            .alpha_modifier
            .commit_slot(surface.sub.is_some()),
        &mut commit.alpha,
    );
    std::mem::swap(
        surface
            .hints
            .content_type
            .commit_slot(surface.sub.is_some()),
        &mut commit.content,
    );

    if surface.hints.color.is_some() || !commit.color.description.is_preserved() {
        let color = surface.hints.color.get_or_insert_with(Default::default);

        let slot = if surface.sub.is_some() {
            &mut color.cached
        } else {
            &mut color.pending
        };

        std::mem::swap(slot, &mut commit.color.description);
    }

    if surface.hints.representation.is_some()
        || commit.color.pending.is_some()
        || commit.color.cached.is_some()
    {
        let repr = surface
            .hints
            .representation
            .get_or_insert_with(Default::default);

        if surface.sub.is_some() {
            std::mem::swap(&mut repr.cached, &mut commit.color.cached)
        } else {
            std::mem::swap(&mut repr.pending, &mut commit.color.pending)
        }
    }

    std::mem::swap(&mut commit.buffer, &mut surface.staged.buffer);
    let damage = std::mem::take(&mut commit.damage);
    commit.damage.extend(surface.damage.iter());
    surface.damage.clear();

    for rect in damage {
        surface.damage.add(rect)
    }

    std::mem::swap(&mut commit.opaque, &mut surface.regions.pending_opaque);
    std::mem::swap(&mut commit.input_region, &mut surface.regions.pending_input);
    std::mem::swap(&mut commit.limits, &mut surface.window.pending_limits);
    std::mem::swap(&mut commit.layer, &mut surface.layer_shell.pending_layout);
    std::mem::swap(&mut commit.serial, &mut surface.xwayland.pending_serial);
}
