//! What captures read from the frame in flight, and the fence that says it is done.
use super::CAPTURE;
use crate::{area, coalesce};
use std::io::Result;
use std::os::fd::{AsFd, OwnedFd};
use stilra_sys::event::Poll;
use stilra_sys_vulkan_api::vk::{CapturePlanes, CaptureUploads};
use wm_core_api::layout::Rect;

#[derive(Default)]
pub struct Readback {
    /// Render fence of the frame in flight; epoll watches it only while `watched`.
    pub(super) fence: Option<OwnedFd>,
    /// The canvas frame `fence` belongs to; another monitor may have drawn a later one.
    pub(super) frame: Option<u64>,
    pub(super) watched: bool,
    pub(super) damage: Option<Rect>,
    /// Scene damage, bounded by the source damage list plus any pending frame.
    pub(super) regions: Vec<Rect>,
    /// Portal window delivery waits for this compose without downloading its pixels.
    pub(super) composition_pending: bool,
    /// Capture epoch recorded for the frame in flight.
    pub(super) submitted_epoch: Option<u64>,
    /// Latest capture epoch whose readback or composition finished cleanly.
    pub(super) completed_epoch: Option<u64>,
    /// When the render fence of the frame in flight signalled.
    pub(super) signalled_ns: Option<u64>,
    /// When the client fences that frame waited on signalled, read with the render fence.
    pub client_wait_ns: Option<u64>,
}

/// Capture interests consumed when a rendered frame completes.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Completed {
    pub(super) damage: Option<Rect>,
    pub(super) composition: bool,
    pub(super) epoch: Option<u64>,
}

/// How the fence of the frame in flight is reported when its flip lands.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum AtFlip {
    /// A capture readback watches the fence; the loop already reported it.
    Watched,
    /// Signalled before the flip: the sync_file carries the time.
    Signalled(u64),
    /// Not signalled or unreadable (late GPU): watch it for this frame.
    Late,
}

pub(super) fn at_flip(watched: bool, signal: impl FnOnce() -> Option<u64>) -> AtFlip {
    if watched {
        AtFlip::Watched
    } else {
        signal().map_or(AtFlip::Late, AtFlip::Signalled)
    }
}

impl Readback {
    /// What this frame's capture readback copies, once `prepare` ran.
    pub fn area(&self) -> Option<Rect> {
        self.damage
    }

    /// Latest capture epoch whose readback or composition finished cleanly.
    pub fn completed_epoch(&self) -> Option<u64> {
        self.completed_epoch
    }

    /// Forget any finished capture readback, e.g. when entering direct scanout.
    pub fn invalidate_completed(&mut self) {
        self.completed_epoch = None;
    }

    /// Capture follows scene damage. Scanout image repair and erasing the
    /// display-only ring are independent of changes to the captured pixels.
    /// `dirty` is the frame's damage when a capture reads the frame, `None`
    /// otherwise; `bounds` the output area. `composition` also waits for completion
    /// when a window stream reads its own surface tree instead of the output.
    pub fn record(
        &mut self,
        dirty: Option<impl Iterator<Item = Rect>>,
        bounds: Rect,
        composition: bool,
        epoch: Option<u64>,
    ) {
        self.fence = None;
        self.composition_pending = composition;

        let Some(dirty) = dirty else {
            self.damage = None;
            self.regions.clear();
            self.submitted_epoch = composition.then_some(epoch).flatten();
            if !composition {
                self.completed_epoch = None;
            }

            return;
        };

        self.submitted_epoch = epoch;
        let changes = self
            .damage
            .into_iter()
            .chain(dirty)
            .map(|rect| rect.clip(bounds));
        coalesce::coalesce(changes, coalesce::UPLOAD, &mut self.regions);
        self.damage = self.regions.iter().copied().reduce(Rect::union);
    }

    /// A capture waits for the frame in flight, with or without a pixel readback.
    pub fn pending(&self) -> bool {
        self.composition_pending || self.damage.is_some()
    }

    /// Whether the GPU still works on this frame.
    pub fn running(&self) -> bool {
        self.fence.as_ref().is_some_and(|fence| {
            matches!(
                stilra_sys_dmabuf::dmabuf::sync_file_ready(fence.as_fd()),
                Ok(false)
            )
        })
    }

    /// Whether the loop waited for the fence of this frame, and it is over.
    pub fn woke(&self) -> bool {
        self.watched && self.signalled_ns.is_none() && self.fence.is_some() && !self.running()
    }

    /// The fence of the frame in flight is held for its flip or readback.
    pub fn holds_fence(&self) -> bool {
        self.fence.is_some()
    }

    pub fn prepare(
        &mut self,
        uploads: &mut impl CaptureUploads,
        planes: CapturePlanes,
    ) -> Result<()> {
        let initialize = stilra_trace::profile::enabled() && !uploads.has_capture_storage();
        self.damage = uploads
            .capture_output(
                planes,
                self.damage.map(area),
                self.regions.iter().copied().map(area),
            )?
            .map(|area| Rect::new(area.x, area.y, area.width as i32, area.height as i32));

        if let Some(selected) = self.damage {
            stilra_trace::profile::instant!("capture-plan", {
                let pixels = |r: Rect| (r.w as u64) * (r.h as u64);
                let reason = if initialize {
                    1
                } else if planes == CapturePlanes::SceneAndPq {
                    2
                } else if self.regions.len() < 2 {
                    3
                } else if uploads.capture_copy_count() == 1 {
                    4
                } else {
                    5
                };
                [
                    reason,
                    self.regions.len() as u64,
                    self.regions.iter().copied().map(pixels).sum(),
                    pixels(selected),
                ]
            });
        }
        Ok(())
    }

    /// Only a capture needs the loop woken at fence completion; the flip event
    /// reports the signal time otherwise.
    pub(super) fn needs_watch(&self) -> bool {
        self.pending()
    }

    /// Consume both delivery interests only after the render completed.
    pub(super) fn complete(&mut self) -> Completed {
        self.fence = None;
        let composition = std::mem::take(&mut self.composition_pending);
        let damage = self.damage.take();
        let epoch = self.submitted_epoch.take();
        Completed {
            damage,
            composition,
            epoch,
        }
    }

    /// A rejected page flip will never signal completion. Use the same
    /// wake as a capture to retire the render before its replacement.
    pub fn watch_held(&mut self, poll: &Poll) -> Result<()> {
        if !self.watched
            && let Some(fence) = &self.fence
        {
            poll.watch(fence.as_fd(), CAPTURE)?;
            self.watched = true;
        }

        Ok(())
    }

    /// The loop needs no more wakeups for the held fence. Closing it is not enough: a driver
    /// can hand out one description for several fences, whose registration then stays.
    pub fn unwatch(&self, poll: &Poll) {
        if self.watched
            && let Some(fence) = &self.fence
            && let Err(error) = poll.unwatch(fence.as_fd())
        {
            stilra_log::debug!("renderer", "gpu: unwatch fence: {error}");
        }
    }

    /// KMS presentation holds the fence until its flip; a readback watches it.
    pub fn hold(&mut self, fence: OwnedFd, poll: &Poll) -> Result<()> {
        self.unwatch(poll);
        self.signalled_ns = None;
        self.watched = self.needs_watch();

        if self.watched {
            poll.watch(fence.as_fd(), CAPTURE)?;
        }

        self.fence = Some(fence);

        Ok(())
    }
}
