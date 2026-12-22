//! Publish completed GPU scene pixels to screencopy and portal readers.
use crate::{COMPLETE, Renderer, area, coalesce};
use std::io::Result;
use std::os::fd::{AsFd, OwnedFd};
use std::sync::Arc;
use stilra_sys::event::Poll;
use stilra_sys_vulkan::vk::{Area, CapturePlanes, Uploads};
use wm_core::layout::Rect;
use wm_core::pixels::PixelStorage;

pub const CAPTURE: u64 = COMPLETE + 2;

#[derive(Default)]
pub struct Readback {
    /// Render fence of the frame in flight; epoll watches it only while `watched`.
    fence: Option<OwnedFd>,
    /// The canvas frame `fence` belongs to; another monitor may have drawn a later one.
    frame: Option<u64>,
    watched: bool,
    damage: Option<Rect>,
    /// Scene damage, bounded by the source damage list plus any pending frame.
    regions: Vec<Rect>,
    /// Portal window delivery waits for this compose without downloading its pixels.
    composition_pending: bool,
    /// When the render fence of the frame in flight signalled.
    signalled_ns: Option<u64>,
    /// When the client fences that frame waited on signalled, read with the render fence.
    pub client_wait_ns: Option<u64>,
}

/// How the fence of the frame in flight is reported when its flip lands.
#[derive(Debug, PartialEq, Eq)]
enum AtFlip {
    /// A capture readback watches the fence; the loop already reported it.
    Watched,
    /// Signalled before the flip: the sync_file carries the time.
    Signalled(u64),
    /// Not signalled or unreadable (late GPU): watch it for this frame.
    Late,
}

fn at_flip(watched: bool, signal: impl FnOnce() -> Option<u64>) -> AtFlip {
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
    ) {
        self.fence = None;
        self.composition_pending = composition;

        let Some(dirty) = dirty else {
            self.damage = None;
            self.regions.clear();
            return;
        };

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

    pub fn prepare(&mut self, uploads: &mut Uploads<'_>, planes: CapturePlanes) -> Result<()> {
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
    fn needs_watch(&self) -> bool {
        self.pending()
    }

    /// Consume both delivery interests only after the render completed.
    fn complete(&mut self) -> Option<Rect> {
        self.fence = None;
        self.composition_pending = false;
        self.damage.take()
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
        {
            let _ = poll.unwatch(fence.as_fd());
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

/// Where a finished capture readback lands: the root's frame copy, its HDR
/// codes and, for a PQ stream, the output colour words.
pub struct CaptureTargets<'a> {
    /// A capture reads the composed frame.
    pub reads_frame: bool,
    /// Size of `frame`: the whole desktop.
    pub size: (i32, i32),
    /// Size of the monitor the frame was drawn for.
    pub drawn: (i32, i32),
    pub frame: &'a mut PixelStorage,
    pub hdr_bytes: &'a mut Vec<u8>,
    pub stream: Option<&'a mut Arc<Vec<u32>>>,
}

impl Renderer {
    /// Holds the fence of the frame just submitted until its flip or readback.
    pub fn hold(&mut self, fence: OwnedFd, poll: &Poll) -> Result<()> {
        self.capture.frame = Some(self.canvas.frame());
        self.capture.hold(fence, poll)
    }

    /// Frees what the held frame used, unless a later frame still runs: beginning the
    /// next one does it then.
    fn reap_held(&mut self) -> Result<()> {
        if self
            .capture
            .frame
            .is_none_or(|frame| frame == self.canvas.frame())
        {
            self.canvas.reap_completed()?;
        }

        Ok(())
    }

    /// When the render fence of the last KMS frame signalled, once; for pacing.
    /// Called when the flip lands: a fence nobody watches is read here.
    pub fn signalled(&mut self, poll: &Poll, sequence: u64) -> Result<Option<u64>> {
        let capture = &mut self.capture;

        let action = match &capture.fence {
            Some(fence) => at_flip(capture.watched, || {
                stilra_sys_vulkan::vk::fence_signal_ns(fence.as_fd())
            }),
            None => AtFlip::Watched,
        };

        let signalled = match action {
            AtFlip::Watched => capture.signalled_ns.take(),
            AtFlip::Signalled(signalled) => {
                let Some(fence) = capture.fence.take() else {
                    return Ok(None);
                };
                stilra_trace::profile::instant!(
                    "frame-fence-signalled",
                    [sequence, signalled, 0, 0]
                );
                drop(self.profile_fence.take());
                self.job_fence_wake(fence.as_fd());
                self.publish_gpu_profile();
                Some(signalled)
            }
            AtFlip::Late => {
                // The lead keeps its CPU-only estimate for this frame (`flip_landed`).
                let Some(fence) = capture.fence.as_ref() else {
                    return Ok(None);
                };
                capture.watched = poll.watch(fence.as_fd(), CAPTURE).is_ok();
                None
            }
        };

        self.capture.client_wait_ns = signalled.and_then(|_| self.canvas.client_wait_ns());

        if let Some(wait) = self.capture.client_wait_ns {
            stilra_trace::profile::instant!("frame-client-wait", [sequence, wait, 0, 0]);
        }

        if signalled.is_some() {
            self.reap_held()?;
        }
        self.canvas.release_unused_upload();
        Ok(signalled)
    }

    /// Arms or updates the idle staging trim timer after a KMS flip completes.
    pub fn staging_completed(&mut self, poll: &Poll, frame_follows: bool) -> Result<()> {
        self.staging.completed(poll, frame_follows, &self.canvas)
    }

    /// The capture fence signalled: notes when, for pacing and the profiler.
    pub fn capture_signalled(&mut self, sequence: u64, poll: &Poll) -> Result<()> {
        let now = stilra_sys::time::monotonic_ns();
        self.capture.unwatch(poll);
        self.capture.signalled_ns = Some(now);
        stilra_trace::profile::instant!("frame-fence-signalled", [sequence, now, 0, 0]);
        drop(self.profile_fence.take());

        if let Some(fence) = self.capture.fence.take() {
            self.job_fence_wake(fence.as_fd());
            self.capture.fence = Some(fence);
        }

        self.publish_gpu_profile();
        self.reap_held()?;
        self.canvas.release_unused_upload();
        Ok(())
    }

    /// Copies the finished capture readback into `targets`.
    pub fn finish_capture(&mut self, targets: CaptureTargets<'_>) -> Result<()> {
        if self.capture.complete().is_none() {
            return Ok(());
        }

        let (w, h) = targets.size;

        let drawn = (targets.drawn.0 as u32, targets.drawn.1 as u32);

        if self.direct || !targets.reads_frame || self.canvas.size() != drawn {
            return Ok(());
        }

        let mut readback = stilra_trace::profile::span!("capture-readback");

        let regions = self.canvas.captured_output()?;
        let codes = self.canvas.captured_codes()?;
        let stride = w as usize * 4;
        let frame_len = stride * h as usize;

        if targets.frame.len() != frame_len {
            *targets.frame = PixelStorage::output(frame_len);
        }

        let mut scene_bytes = 0;
        let mut count = 0;
        for (area, bytes) in regions {
            if readback.is_some() {
                scene_bytes += bytes.len() as u64;
                count += 1;
            }
            copy_plane(targets.frame, stride, area, bytes);
        }

        if let Some(span) = &mut readback {
            span.set_arg(0, scene_bytes);
            span.set_arg(1, codes.map_or(0, |(_, bytes)| bytes.len() as u64));
            span.set_arg(2, count);
            span.set_arg(3, 1);
        }
        let Some((area, codes)) = codes else {
            return Ok(());
        };

        targets.hdr_bytes.resize(frame_len, 0);
        copy_plane(targets.hdr_bytes, stride, area, codes);

        if let Some(words) = targets.stream {
            copy_stream_codes(Arc::make_mut(words).as_mut_slice(), stride, area, codes);
        }

        Ok(())
    }
}

fn copy_plane(destination: &mut [u8], stride: usize, area: Area, bytes: &[u8]) {
    let width = area.width as usize * 4;
    let start = area.y as usize * stride + area.x as usize * 4;

    if width == stride {
        destination[start..start + bytes.len()].copy_from_slice(bytes);
        return;
    }

    for (row, source) in destination[start..]
        .chunks_mut(stride)
        .zip(bytes.chunks_exact(width))
    {
        row[..width].copy_from_slice(source);
    }
}

#[cfg(target_endian = "little")]
fn copy_stream_codes(words: &mut [u32], stride: usize, area: Area, codes: &[u8]) {
    copy_plane(
        stilra_sys::memory::pixel_bytes_mut(words),
        stride,
        area,
        codes,
    );
}

#[cfg(target_endian = "big")]
fn copy_stream_codes(words: &mut [u32], stride: usize, area: Area, codes: &[u8]) {
    let width = area.width as usize;
    let stride = stride / 4;
    let start = area.y as usize * stride + area.x as usize;

    for (row, source) in words[start..]
        .chunks_mut(stride)
        .zip(codes.chunks_exact(width * 4))
    {
        for (word, code) in row[..width].iter_mut().zip(source.as_chunks::<4>().0) {
            *word = u32::from_le_bytes(*code);
        }
    }
}

#[cfg(test)]
mod tests;
