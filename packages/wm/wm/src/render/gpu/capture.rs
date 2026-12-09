//! Publish completed GPU scene pixels to screencopy and portal readers.
use super::{COMPLETE, scene};
use crate::backend::kms::Pixels;
use crate::state::State;
use std::io::Result;
use std::os::fd::{AsFd, OwnedFd};
use std::sync::Arc;
use stilra_sys::event::Poll;
use stilra_sys::vk::{Area, Uploads};
use wm_core::layout::Rect;

pub(crate) const CAPTURE: u64 = COMPLETE + 2;

#[derive(Default)]
pub(super) struct Readback {
    /// Render fence of the frame in flight; epoll watches it only while `watched`.
    fence: Option<OwnedFd>,
    watched: bool,
    damage: Option<Rect>,
    /// When the render fence of the frame in flight signalled.
    signalled_ns: Option<u64>,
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
    /// Capture follows scene damage. Scanout image repair and erasing the
    /// display-only ring are independent of changes to the captured pixels.
    pub fn record(&mut self, state: &mut State) {
        self.fence = None;

        if state.capture.reads_frame() {
            state.capture.record(&state.dirty);
            self.damage = self
                .damage
                .into_iter()
                .chain(state.dirty.iter())
                .reduce(Rect::union)
                .map(|damage| damage.clip(state.bounds()))
                .filter(|damage| !damage.is_empty());
        } else {
            self.damage = None;
        }
    }

    pub fn prepare(&mut self, uploads: &mut Uploads<'_>, enabled: bool) -> Result<()> {
        self.damage = uploads
            .capture_output(enabled, self.damage.map(scene::area))?
            .map(|area| Rect::new(area.x, area.y, area.width as i32, area.height as i32));

        Ok(())
    }

    /// Only a capture needs the loop woken at fence completion; the flip event
    /// reports the signal time otherwise.
    fn needs_watch(&self) -> bool {
        self.damage.is_some()
    }

    /// Nested presentation has no flip event: the fence is watched for the profiler too.
    pub fn watch(&mut self, fence: OwnedFd, poll: &Poll, profile: bool) -> Result<()> {
        self.signalled_ns = None;
        self.watched = false;

        if self.damage.is_some() || profile {
            poll.watch(fence.as_fd(), CAPTURE)?;
            self.watched = true;
            self.fence = Some(fence);
        }

        Ok(())
    }

    /// KMS presentation holds the fence until its flip; a readback watches it.
    pub fn hold(&mut self, fence: OwnedFd, poll: &Poll) -> Result<()> {
        self.signalled_ns = None;
        self.watched = self.needs_watch();

        if self.watched {
            poll.watch(fence.as_fd(), CAPTURE)?;
        }

        self.fence = Some(fence);

        Ok(())
    }
}

impl State {
    pub(crate) fn gpu_capture_ready(&self) -> bool {
        self.gpu
            .as_ref()
            .is_none_or(|gpu| gpu.software || gpu.capture.damage.is_none())
    }

    pub(crate) fn gpu_captured_hdr(&self) -> bool {
        self.gpu.as_ref().is_some_and(|gpu| !gpu.software) && self.output_color.is_some()
    }

    /// When the render fence of the last KMS frame signalled, once; for pacing.
    /// Called when the flip lands: a fence nobody watches is read here.
    pub(crate) fn gpu_signalled(&mut self, poll: &Poll) -> Option<u64> {
        let sequence = self.seq;
        let gpu = self.gpu.as_mut()?;
        let capture = &mut gpu.capture;

        let action = match &capture.fence {
            Some(fence) => at_flip(capture.watched, || {
                stilra_sys::vk::fence_signal_ns(fence.as_fd())
            }),
            None => AtFlip::Watched,
        };

        match action {
            AtFlip::Watched => capture.signalled_ns.take(),
            AtFlip::Signalled(signalled) => {
                let fence = capture.fence.take()?;
                stilra_trace::profile::instant!(
                    "frame-fence-signalled",
                    [sequence, signalled, 0, 0]
                );
                drop(gpu.profile_fence.take());
                gpu.job_fence_wake(fence.as_fd());
                gpu.publish_gpu_profile();
                Some(signalled)
            }
            AtFlip::Late => {
                // The lead keeps its CPU-only estimate for this frame (`flip_landed`).
                let fence = capture.fence.as_ref()?;
                capture.watched = poll.watch(fence.as_fd(), CAPTURE).is_ok();
                None
            }
        }
    }

    pub(crate) fn gpu_capture_wake(&mut self, poll: &Poll) {
        let sequence = self.seq;

        if let Some(gpu) = &mut self.gpu {
            let now = stilra_sys::time::monotonic_ns();
            gpu.capture.signalled_ns = Some(now);
            stilra_trace::profile::instant!("frame-fence-signalled", [sequence, now, 0, 0]);
            drop(gpu.profile_fence.take());

            if let Some(fence) = gpu.capture.fence.take() {
                gpu.job_fence_wake(fence.as_fd());
                gpu.capture.fence = Some(fence);
            }

            gpu.publish_gpu_profile();
        }

        if self
            .gpu
            .as_ref()
            .is_some_and(|gpu| gpu.capture.fence.is_some())
            && let Err(error) = self.finish_gpu_capture()
            && let Some(gpu) = self.gpu.take()
        {
            self.gpu_lost(gpu, error, poll);
        }
    }

    pub(super) fn finish_gpu_capture(&mut self) -> Result<()> {
        let Some(gpu) = &mut self.gpu else {
            return Ok(());
        };

        gpu.capture.fence = None;

        if gpu.capture.damage.take().is_none() {
            return Ok(());
        }

        if gpu.software
            || !self.capture.reads_frame()
            || gpu.canvas.size() != (self.w as u32, self.h as u32)
        {
            return Ok(());
        }

        let _readback = stilra_trace::profile::span!("capture-readback");

        let Some((area, bytes)) = gpu.canvas.captured_output()? else {
            return Ok(());
        };

        let codes = gpu.canvas.captured_codes()?;
        let stride = self.w as usize * 4;
        let frame_len = stride * self.h as usize;

        if self.frame.len() != frame_len {
            self.frame = crate::state::PixelStorage::output(frame_len);
        }

        copy_plane(&mut self.frame, stride, area, bytes);

        let Some((area, codes)) = codes else {
            return Ok(());
        };

        self.capture.hdr_bytes.resize(frame_len, 0);
        copy_plane(&mut self.capture.hdr_bytes, stride, area, codes);

        if self.capture.reads_pq_stream()
            && let Some(output) = &mut self.output_color
            && let Pixels::Memory(words) = &mut output.pixels
        {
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
mod tests {
    use super::*;

    #[test]
    fn only_a_capture_watches_the_fence() {
        let mut readback = Readback::default();
        assert!(!readback.needs_watch());
        readback.damage = Some(Rect::new(0, 0, 1, 1));
        assert!(readback.needs_watch());
    }

    #[test]
    fn flip_reports_the_signal_time_of_an_unwatched_fence() {
        assert_eq!(at_flip(false, || Some(7)), AtFlip::Signalled(7));
        assert_eq!(
            at_flip(true, || panic!("a watched fence is not read")),
            AtFlip::Watched
        );
    }

    #[test]
    fn late_fence_is_watched_for_that_frame() {
        assert_eq!(at_flip(false, || None), AtFlip::Late);
    }
}
