//! Publish completed GPU scene pixels to screencopy and portal readers.
use super::{COMPLETE, scene};
use crate::backend::kms::Pixels;
use crate::state::State;
use std::io::Result;
use std::os::fd::{AsFd, OwnedFd};
use std::sync::Arc;
use stilra_sys::event::Poll;
use stilra_sys::vk::Uploads;
use wm_core::layout::Rect;

pub(crate) const CAPTURE: u64 = COMPLETE + 2;

#[derive(Default)]
pub(super) struct Readback {
    fence: Option<OwnedFd>,
    damage: Option<Rect>,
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

    /// KMS and nested presentation own a separate completion event.
    pub fn watch(&mut self, fence: OwnedFd, poll: &Poll, profile: bool) -> Result<()> {
        if self.damage.is_some() || profile {
            poll.watch(fence.as_fd(), CAPTURE)?;
            self.fence = Some(fence);
        }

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

    pub(crate) fn gpu_capture_wake(&mut self, poll: &Poll) {
        if let Some(gpu) = &mut self.gpu {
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
        let Some(damage) = gpu.capture.damage.take() else {
            return Ok(());
        };

        if gpu.software
            || !self.capture.reads_frame()
            || gpu.canvas.size() != (self.w as u32, self.h as u32)
        {
            return Ok(());
        }

        let _readback = stilra_trace::profile::span!("capture-readback");

        if let Some(bytes) = gpu.canvas.captured_output()? {
            let codes = gpu.canvas.captured_codes()?;

            if self.frame.len() != bytes.len() {
                self.frame = crate::state::PixelStorage::output(bytes.len());
            }

            if codes.is_some() {
                self.capture.hdr_bytes.resize(bytes.len(), 0);
            }

            let damage = damage.clip(Rect::new(0, 0, self.w, self.h));
            let stride = self.w as usize * 4;
            let width = damage.w as usize * 4;

            if codes.is_none() && width == stride {
                let start = damage.y as usize * stride;
                let end = start + damage.h as usize * stride;
                self.frame[start..end].copy_from_slice(&bytes[start..end]);

                return Ok(());
            }

            let mut stream_words = if codes.is_some() && self.capture.reads_pq_stream() {
                self.output_color.as_mut().and_then(|output| {
                    let Pixels::Memory(words) = &mut output.pixels else {
                        return None;
                    };

                    Some(Arc::make_mut(words).as_mut_slice())
                })
            } else {
                None
            };

            for y in damage.y..damage.y + damage.h {
                let offset = y as usize * stride + damage.x as usize * 4;
                self.frame[offset..offset + width].copy_from_slice(&bytes[offset..offset + width]);

                let Some(codes) = codes else {
                    continue;
                };

                let row = &codes[offset..offset + width];
                self.capture.hdr_bytes[offset..offset + width].copy_from_slice(row);

                if let Some(words) = stream_words.as_deref_mut() {
                    for (word, code) in words[offset / 4..(offset + width) / 4]
                        .iter_mut()
                        .zip(row.as_chunks::<4>().0)
                    {
                        *word = u32::from_le_bytes(*code);
                    }
                }
            }
        }

        Ok(())
    }
}
