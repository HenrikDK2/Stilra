//! State of a commit deferred behind its dma-buf fence or copy (`State::defer_dma`).
use crate::{
    effects::Region,
    handlers::commit_timing::Scheduler,
    state::{InputRegionUpdate, State, Surface},
};

use std::os::fd::OwnedFd;
use wayland_protocols::wp::presentation_time::server::wp_presentation_feedback;
use wayland_server::protocol::{wl_buffer::WlBuffer, wl_callback::WlCallback};
use wm_buffer::staged::Update;

impl State {
    pub(crate) fn timed_queue_state(&self) -> (bool, Option<u64>, bool) {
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

        (queued, next, ready)
    }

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

#[derive(Default)]
pub(super) struct Color {
    pub(super) description: Update<stilra_color::ColorDescription>,
    pub(super) pending: Option<crate::handlers::color_representation::PendingRepresentation>,
    pub(super) cached: Option<wm_buffer::representation::SurfaceRepresentation>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CopyState {
    Start,
    Waiting,
    Ready,
    /// The failed old-device copy may recover on the selected replacement.
    ReadyRetry,
}

impl CopyState {
    pub(super) fn ready(self) -> bool {
        matches!(self, Self::Ready | Self::ReadyRetry)
    }
}

/// How a commit's buffer is acquired.
#[derive(Clone, Copy)]
pub(super) struct AcquireFlags {
    /// The buffer came with an explicit acquire point (`fence` waits on it).
    pub(super) explicit: bool,
    /// `fence_timeout` expired: the renderer must not wait for this commit's writes.
    pub(super) dropped: bool,
}

pub(super) struct Commit {
    pub(super) roleless: bool,
    pub(super) copy: CopyState,
    pub(super) tree: Option<std::rc::Rc<crate::handlers::subsurface_commit::Tree>>,
    pub(super) drag_offset: Option<(i32, i32)>,
    pub(super) timing: crate::handlers::commit_timing::Constraint,
    pub(super) timing_blocked: bool,
    pub(super) geometry: Option<(i32, i32, i32, i32)>,
    pub(super) scale: crate::scale::surface::Geometry,
    // Keep any shm attachment busy while an earlier dma-buf fence is pending.
    pub(super) shm_lease: Option<crate::render::direct::DirectPresent>,
    pub(super) presentation: Vec<wp_presentation_feedback::WpPresentationFeedback>,
    pub(super) hint: Option<bool>,
    pub(super) blur: Option<Region>,
    pub(super) alpha: Option<u32>,
    pub(super) content: Option<crate::handlers::content_type::Kind>,
    pub(super) color: Color,
    pub(super) fence: Option<OwnedFd>,
    /// Expires when a GPU buffer's fence stays pending too long: the commit then applies
    /// without it (`defer_dma`).
    pub(super) fence_timeout: Option<std::rc::Rc<stilra_sys::event::Timer>>,
    /// The shm damage copy running off the event loop (`state/shm_copy.rs`).
    pub(super) shm_copy: Option<crate::state::shm_copy::Ticket>,
    pub(super) acquire: AcquireFlags,
    pub(super) buffer: Update<WlBuffer>,
    pub(super) damage: Vec<wm_core::layout::Rect>,
    pub(super) callbacks: Vec<WlCallback>,
    pub(super) opaque: Option<Region>,
    pub(super) input_region: InputRegionUpdate,
    pub(super) limits: wm_core::floating::Limits,
    pub(super) layer: crate::state::layers::LayerLayout,
    pub(super) serial: Option<u64>,
    pub(super) profile_received_ns: u64,
}

impl Commit {
    pub(super) fn snapshot(
        surface: &mut Surface,
        callbacks: Option<usize>,
        fence: Option<OwnedFd>,
        needs_copy: bool,
        explicit: bool,
    ) -> Self {
        let timing = surface.frames.timing.constraint(surface.sub.is_some());
        let timed = timing.wait || timing.at.is_some();

        let shm_lease = surface
            .staged
            .buffer
            .as_set()
            .and_then(crate::render::direct::DirectPresent::from_resource);
        Self {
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
                .drain(
                    surface.frames.committed..callbacks.unwrap_or(surface.frames.callbacks.len()),
                )
                .collect(),
        }
    }

    pub(super) fn enqueue(mut self, surface: &mut Surface, scheduler: &mut Scheduler) {
        self.swap(surface);
        surface.dma.coalesce(&mut self);
        stilra_trace::profile::instant!(
            "surface-queued",
            [
                surface.id.into(),
                self.profile_received_ns,
                u64::from(self.fence.is_some()),
                u64::from(self.timing_blocked),
            ]
        );
        scheduler.queued |= self.timing_blocked;
        surface.dma.queue.push_back(self);
    }

    // Exchange just the state owned by this commit. Requests received while its
    // fence is pending stay on the surface for the next commit.
    pub(super) fn swap(&mut self, surface: &mut Surface) {
        std::mem::swap(
            &mut self.profile_received_ns,
            &mut surface.trace.received_ns,
        );
        std::mem::swap(&mut self.drag_offset, &mut surface.drag.pending_offset);
        std::mem::swap(
            surface.frames.timing.slot(surface.sub.is_some()),
            &mut self.timing,
        );
        std::mem::swap(&mut surface.content.pending, &mut self.geometry);
        std::mem::swap(&mut surface.scaling.pending, &mut self.scale);

        let feedback = if surface.sub.is_some() {
            &mut surface.frames.presentation.cached
        } else {
            &mut surface.frames.presentation.pending
        };
        std::mem::swap(feedback, &mut self.presentation);
        std::mem::swap(
            surface.hints.tearing.commit_slot(surface.sub.is_some()),
            &mut self.hint,
        );
        std::mem::swap(
            surface.material.blur.commit_slot(surface.sub.is_some()),
            &mut self.blur,
        );
        std::mem::swap(
            surface
                .hints
                .alpha_modifier
                .commit_slot(surface.sub.is_some()),
            &mut self.alpha,
        );
        std::mem::swap(
            surface
                .hints
                .content_type
                .commit_slot(surface.sub.is_some()),
            &mut self.content,
        );

        if surface.hints.color.is_some() || !self.color.description.is_preserved() {
            let color = surface.hints.color.get_or_insert_with(Default::default);

            let slot = if surface.sub.is_some() {
                &mut color.cached
            } else {
                &mut color.pending
            };
            std::mem::swap(slot, &mut self.color.description);
        }

        if surface.hints.representation.is_some()
            || self.color.pending.is_some()
            || self.color.cached.is_some()
        {
            let repr = surface
                .hints
                .representation
                .get_or_insert_with(Default::default);

            if surface.sub.is_some() {
                std::mem::swap(&mut repr.cached, &mut self.color.cached)
            } else {
                std::mem::swap(&mut repr.pending, &mut self.color.pending)
            }
        }

        std::mem::swap(&mut self.buffer, &mut surface.staged.buffer);
        let damage = std::mem::take(&mut self.damage);
        self.damage.extend(surface.damage.iter());
        surface.damage.clear();

        for rect in damage {
            surface.damage.add(rect)
        }

        std::mem::swap(&mut self.opaque, &mut surface.regions.pending_opaque);
        std::mem::swap(&mut self.input_region, &mut surface.regions.pending_input);
        std::mem::swap(&mut self.limits, &mut surface.window.pending_limits);
        std::mem::swap(&mut self.layer, &mut surface.layer_shell.pending_layout);
        std::mem::swap(&mut self.serial, &mut surface.xwayland.pending_serial);
    }
}
