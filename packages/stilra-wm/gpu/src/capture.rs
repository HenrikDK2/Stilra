//! Publish completed GPU scene pixels to screencopy and portal readers.
use crate::{COMPLETE, Renderer};
use std::io::Result;
use std::os::fd::{AsFd, OwnedFd};
use std::sync::Arc;
use stilra_sys::event::Poll;
use stilra_sys_vulkan_api::vk::Area;
use wm_core_api::pixels::PixelStorage;

mod readback;

pub use readback::Readback;
use readback::{AtFlip, at_flip};

pub const CAPTURE: u64 = COMPLETE + 2;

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

impl<C: stilra_sys_vulkan_api::vk::RenderCanvas> Renderer<C> {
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
            Some(fence) => at_flip(capture.watched, || C::fence_signal_ns(fence.as_fd())),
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
    pub fn staging_completed(
        &mut self,
        poll: &Poll,
        frame_follows: bool,
        extra_deadline: Option<u64>,
    ) -> Result<()> {
        self.staging
            .completed(poll, frame_follows, &self.canvas, extra_deadline)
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
        let completed = self.capture.complete();
        let drawn = (targets.drawn.0 as u32, targets.drawn.1 as u32);

        if completed.damage.is_none() {
            if completed.composition
                && !self.direct
                && !targets.reads_frame
                && self.canvas.size() == drawn
            {
                self.capture.completed_epoch = completed.epoch;
            }

            return Ok(());
        }

        let (w, h) = targets.size;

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

        if let Some((area, codes)) = codes {
            targets.hdr_bytes.resize(frame_len, 0);
            copy_plane(targets.hdr_bytes, stride, area, codes);

            if let Some(words) = targets.stream {
                copy_stream_codes(Arc::make_mut(words).as_mut_slice(), stride, area, codes);
            }
        }

        self.capture.completed_epoch = completed.epoch;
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
