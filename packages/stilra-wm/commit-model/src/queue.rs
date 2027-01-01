//! Commits deferred behind their dma-buf fence or copy: the queue of one surface and
//! the subsurface trees that latch together. Taking a commit from a surface and
//! applying it stay with the compositor.

use crate::{direct::DirectPresent, fallback::Fallback, readback::Readback};
use crate::{representation::PendingRepresentation, timing::Constraint};
use std::cell::Cell;
use std::collections::VecDeque;
use std::os::fd::OwnedFd;
use stilra_sys_vulkan_import::external::HostBuffer;
use wayland_protocols::wp::presentation_time::server::wp_presentation_feedback;
use wayland_server::Resource;
use wayland_server::backend::ObjectId;
use wayland_server::protocol::{
    wl_buffer::WlBuffer, wl_callback::WlCallback, wl_surface::WlSurface,
};
use wm_buffer::{dmabuf::Image, staged::Update};
use wm_core_api::layout::Rect;
use wm_effects::Region;
use wm_output::scale::surface::Geometry;
use wm_surface_model::{layer_layout::LayerLayout, regions::InputRegionUpdate};
use wm_trace_model::ContentKind;

/// One synchronized subsurface's place in the tree that latches with its root.
pub struct Layout {
    pub child: WlSurface,
    pub offset: Option<(i32, i32)>,
    pub parent: ObjectId,
    pub role: ObjectId,
    pub rank: Option<isize>,
}

pub struct Tree {
    pub members: Vec<(WlSurface, Cell<bool>)>,
    pub layout: Vec<Layout>,
}

impl Tree {
    /// A role can retire its queue while the wl_surface survives. The remaining
    /// members must wait only for commits that still belong to this tree.
    #[inline]
    pub fn retire(&self, surface: &WlSurface) {
        if let Some((_, retired)) = self.members.iter().find(|(member, _)| member == surface) {
            retired.set(true);
        }
    }

    #[inline]
    pub fn members(&self) -> impl Iterator<Item = &WlSurface> {
        self.members
            .iter()
            .filter_map(|(member, retired)| (!retired.get()).then_some(member))
    }
}
#[derive(Default)]
pub struct Color {
    pub description: Update<stilra_color::ColorDescription>,
    pub pending: Option<PendingRepresentation>,
    pub cached: Option<wm_buffer::representation::SurfaceRepresentation>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CopyState {
    Start,
    Waiting,
    Ready,
    /// The failed old-device copy may recover on the selected replacement.
    ReadyRetry,
}

impl CopyState {
    #[inline]
    pub fn ready(self) -> bool {
        matches!(self, Self::Ready | Self::ReadyRetry)
    }
}

/// How a commit's buffer is acquired.
#[derive(Clone, Copy)]
pub struct AcquireFlags {
    /// The buffer came with an explicit acquire point (`fence` waits on it).
    pub explicit: bool,
    /// `fence_timeout` expired: the renderer must not wait for this commit's writes.
    pub dropped: bool,
}

pub struct Commit {
    pub roleless: bool,
    pub copy: CopyState,
    pub tree: Option<std::rc::Rc<Tree>>,
    pub drag_offset: Option<(i32, i32)>,
    pub timing: Constraint,
    pub timing_blocked: bool,
    pub geometry: Option<Rect>,
    pub scale: Geometry,
    // Keep any shm attachment busy while an earlier dma-buf fence is pending.
    pub shm_lease: Option<DirectPresent>,
    pub presentation: Vec<wp_presentation_feedback::WpPresentationFeedback>,
    pub hint: Option<bool>,
    pub blur: Option<Region>,
    pub alpha: Option<u32>,
    pub content: Option<ContentKind>,
    pub color: Color,
    pub fence: Option<OwnedFd>,
    /// Expires when a GPU buffer's fence stays pending too long: the commit then applies
    /// without it (`defer_dma`).
    pub fence_timeout: Option<std::rc::Rc<stilra_sys::event::Timer>>,
    /// The shm damage copy running off the event loop (`commit/shm_copy.rs`).
    pub shm_copy: Option<wm_buffer::shm::copies::Ticket>,
    pub acquire: AcquireFlags,
    pub buffer: Update<WlBuffer>,
    pub damage: Vec<Rect>,
    pub callbacks: Vec<WlCallback>,
    pub opaque: Option<Region>,
    pub input_region: InputRegionUpdate,
    pub limits: wm_core_api::floating::Limits,
    pub layer: LayerLayout,
    pub serial: Option<u64>,
    pub profile_received_ns: u64,
}

#[derive(Default)]
pub struct Pending {
    pub queue: VecDeque<Commit>,
    pub fallback: Fallback,
    pub retain_pixels: bool,
    /// The shown buffer's write fence timed out: nothing waits on its implicit fence.
    pub writes_dropped: bool,
    pub active_copy: Option<Readback>,
    /// `active_copy` imports the current buffer after it left a plane
    /// (`State::import_lease`); later commits queue behind it.
    pub restoring: bool,
    pub spare: Option<HostBuffer>,
    /// Scratch of the Y'CbCr decode; allocated on the first YCbCr commit.
    pub yuv: Option<wm_buffer::dmabuf::yuv::Decoding>,
    pub current: Option<WlBuffer>,
}

impl Commit {
    /// A commit that only swaps the buffer, with its damage and scale. Anything else
    /// it carries (callbacks, feedback, timing, a tree, or a state change) must still
    /// apply in order.
    #[inline]
    fn replaceable(&self) -> bool {
        self.tree.is_none()
            && !self.roleless
            && !self.timing_blocked
            && !self.acquire.explicit
            && self.callbacks.is_empty()
            && self.presentation.is_empty()
            && self.shm_lease.is_none()
            && !self.copy.ready()
            && !self.timing.set
            && !self.timing.wait
            && self.timing.at.is_none()
            && self.drag_offset.is_none()
            && self.geometry.is_none()
            && self.hint.is_none()
            && self.blur.is_none()
            && self.alpha.is_none()
            && self.content.is_none()
            && self.color.description.is_preserved()
            && self.color.pending.is_none()
            && self.color.cached.is_none()
            && self.opaque.is_none()
            && matches!(self.input_region, InputRegionUpdate::Preserve)
            && self.serial.is_none()
            && self
                .buffer
                .as_set()
                .is_some_and(|buffer| buffer.data::<Image>().is_some() && buffer.is_alive())
    }

    /// `next` leaves in place everything `self` would have left in place.
    #[inline]
    fn superseded_by(&self, next: &Self) -> bool {
        next.tree.is_none()
            && !next.roleless
            && next.buffer.as_set().is_some()
            && next.scale == self.scale
            && next.limits.min == self.limits.min
            && next.limits.max == self.limits.max
            && next.layer == self.layer
    }
}

impl Pending {
    /// Merges `next` into the commit at the tail of the queue when that commit has
    /// not started and nothing it carries is observable. The superseded buffer is
    /// released at once; its damage joins the newer commit.
    #[inline]
    pub fn coalesce(&mut self, next: &mut Commit) -> bool {
        let busy = self.queue.len() == 1 && self.active_copy.is_some();

        if busy
            || !self
                .queue
                .back()
                .is_some_and(|tail| tail.replaceable() && tail.superseded_by(next))
        {
            return false;
        }

        let tail = self.queue.pop_back().expect("checked tail");
        stilra_trace::profile::instant!(
            "surface-superseded",
            [0, tail.profile_received_ns, next.profile_received_ns, 1]
        );
        next.damage.extend(tail.damage);

        if let Some(old) = tail.buffer.into_set() {
            old.release();
        }

        true
    }

    #[inline]
    pub fn placeholder(&self) -> bool {
        !matches!(self.fallback, Fallback::None)
    }

    #[inline]
    pub fn replace_placeholder(&mut self, placeholder: bool) -> bool {
        self.fallback.replace(placeholder)
    }

    /// A retry permission belongs only to content currently showing a placeholder.
    #[inline]
    pub fn request_recovery(&mut self) {
        if self.placeholder() && self.current.is_some() {
            self.fallback = Fallback::RetryPending;
        }
    }

    #[inline]
    pub fn recovery_pending(&self) -> bool {
        matches!(self.fallback, Fallback::RetryPending)
    }

    /// Cancellation leaves missing content missing until a new import succeeds.
    #[inline]
    pub fn cancel_recovery(&mut self) {
        if self.recovery_pending() {
            self.fallback = Fallback::Placeholder;
        }
    }

    #[inline]
    pub fn take_recovery(&mut self) -> Option<WlBuffer> {
        if self.current.is_none() {
            self.cancel_recovery();
        }

        if !self.recovery_pending()
            || self.restoring
            || self.active_copy.is_some()
            || !self.queue_empty()
        {
            return None;
        }

        self.cancel_recovery();
        self.current.clone()
    }

    #[inline]
    pub fn restoring(&self) -> bool {
        self.restoring
    }

    /// No commit waits here: the next one applies at once.
    #[inline]
    pub fn idle(&self) -> bool {
        self.queue.is_empty() && !self.restoring
    }

    /// Bytes of the kept readback host buffer (profiler memory gauge).
    #[inline]
    pub fn spare_bytes(&self) -> usize {
        self.spare.as_ref().map_or(0, HostBuffer::bytes)
    }

    /// Last color change waiting to apply before the next commit.
    #[inline]
    pub fn queued_color(
        &self,
    ) -> Option<wm_buffer::staged::Update<stilra_color::ColorDescription>> {
        self.queue
            .iter()
            .rev()
            .find(|commit| !commit.color.description.is_preserved())
            .map(|commit| commit.color.description)
    }

    /// Frees the kept readback host buffer; the next readback allocates it again.
    #[inline]
    pub fn drop_spare(&mut self) {
        self.spare = None;
    }

    #[inline]
    pub fn leave_copy_path(&mut self) {
        self.spare = None;
        self.replace_placeholder(false);
        self.retain_pixels = false;
    }

    #[inline]
    pub fn queue_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// The off-loop copy of the newest deferred commit, if it has one.
    #[inline]
    pub fn tail_copy(&self) -> Option<&wm_buffer::shm::copies::Ticket> {
        self.queue
            .back()
            .and_then(|commit| commit.shm_copy.as_ref())
    }

    /// Deferred commits waiting here (commit-path verify digest).
    #[inline]
    pub fn queue_len(&self) -> usize {
        self.queue.len()
    }

    #[inline]
    pub fn queues(&self, buffer: &WlBuffer) -> bool {
        self.queue
            .iter()
            .any(|commit| commit.buffer.as_set() == Some(buffer))
    }

    #[inline]
    pub fn holds(&self, buffer: &WlBuffer) -> bool {
        self.current.as_ref() == Some(buffer) || self.queues(buffer)
    }
}
